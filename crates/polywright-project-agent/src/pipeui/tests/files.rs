//! Panels and the project's files: a form that writes its file, outside
//! edits that reach it, live reload, panels reloaded as their files change,
//! UI state, and images.

use std::io::Cursor;
use std::time::Duration;

use image::{ImageFormat, Rgba, RgbaImage};
use pipeui_core::recipes;
use polywright_core::worker::ImageSource;
use polywright_testkit::{every, wait_until};

use super::*;

fn editor() -> Value {
    recipes::get("config-editor").unwrap().document()
}

#[test]
fn a_form_writes_its_file_and_outside_edits_reach_it() {
    let rig = rig(
        Vec::new(),
        AutonomyLevel::Balanced,
        vec![view(editor(), true)],
    );
    let root = rig.project.root.clone();
    let mut harness = rig.start();
    panels(&mut harness);
    harness.until("the form shows the default", &|seen| {
        updated(seen, "config-editor", "editor", "value")
    });
    let schema = Mime::parse("application/json; schema=settings").unwrap();
    let settings = json!({"title": "Notes", "per_page": 80, "drafts": true, "theme": "dark"});
    element(
        &harness,
        "config-editor",
        ElementEvent {
            node: "editor".to_owned(),
            port: "submit".to_owned(),
            signal: Payload::json_as(schema, &settings),
        },
    );
    let file = root.join("config/settings.json");
    wait_until("the form's file is written", &mut || {
        std::fs::read_to_string(&file).is_ok_and(|text| text.contains("Notes"))
    });
    harness.until("the save is noted", &|seen| {
        updated(seen, "config-editor", "saved", "value")
    });
    let before = harness.count(&|event| {
        updated(
            std::slice::from_ref(event),
            "config-editor",
            "editor",
            "value",
        )
    });
    // Under load the OS can lose a write, so keep making fresh ones.
    let mut rewrite = every(Duration::from_millis(250), |n| {
        std::fs::write(
            &file,
            format!(r#"{{"title": "Edited {n}", "per_page": 90}}"#),
        )
        .unwrap();
    });
    harness.until_while("the outside edit reaches the form", &mut rewrite, &|seen| {
        let values = seen
            .iter()
            .filter(|event| {
                updated(
                    std::slice::from_ref(event),
                    "config-editor",
                    "editor",
                    "value",
                )
            })
            .count();
        values > before
    });
    // A picture's change reaches the window, for its cached texture; the
    // form's file, which no web surface serves, never does.
    std::fs::create_dir_all(root.join("art")).unwrap();
    let logo = root.join("art/logo.png");
    let mut rewrite = every(Duration::from_millis(250), |n| {
        std::fs::write(&logo, format!("png{n}")).unwrap();
    });
    harness.until_while("the picture's change reaches the window", &mut rewrite, &|seen| {
        seen.iter().any(|event| {
            matches!(event, Event::PipeFilesChanged { paths } if paths.contains(&"art/logo.png".to_owned()))
        })
    });
    let settings = harness.count(&|event| {
        matches!(event, Event::PipeFilesChanged { paths } if paths.contains(&"config/settings.json".to_owned()))
    });
    assert_eq!(settings, 0);
    harness.stop();
}

#[test]
fn ui_state_is_saved_once_it_settles_and_comes_back_with_the_panel() {
    let rig = rig(
        Vec::new(),
        AutonomyLevel::Balanced,
        vec![view(editor(), true)],
    );
    let root = rig.project.root.clone();
    let mut harness = rig.start();
    panels(&mut harness);
    harness.send(Command::Pipe(PipeCommand::SaveUiState {
        panel: "config-editor".to_owned(),
        state: json!({"tab": 3}),
    }));
    let file = root.join(".polywright/local/pipeui/ui/config-editor.json");
    wait_until("the UI state is written", &mut || file.exists());
    let rig = harness.stop();
    let mut again = rig.start();
    let listed = panels(&mut again);
    assert_eq!(listed[0].ui_state, Some(json!({"tab": 3})));
    again.stop();
}

#[test]
fn panels_reload_as_their_files_and_the_workspace_change() {
    let rig = rig(
        Vec::new(),
        AutonomyLevel::Balanced,
        vec![view(editor(), false)],
    );
    let root = rig.project.root.clone();
    let mut harness = rig.start();
    let listed = panels(&mut harness);
    assert!(!listed[0].accepted);
    // A task lands a new version of the panel: its file changes on disk.
    let mut edited = editor();
    edited["description"] = json!("Edited");
    let mut renamed = view(edited, false);
    renamed.title = "Renamed".to_owned();
    save(&harness.rig, vec![renamed.clone()]);
    let folder = root.join(".polywright/panels/config-editor");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.txt"), "touched").unwrap();
    harness.next(
        "the panel reloads",
        &|event| matches!(event, Event::PipePanels(panels) if panels[0].title == "Renamed"),
    );
    // The user accepts it by hand: workspace.toml changes.
    renamed.accepted = true;
    save(&harness.rig, vec![renamed]);
    std::fs::write(root.join(".polywright/workspace.toml"), "# accepted\n").unwrap();
    harness.next(
        "the panel runs live",
        &|event| matches!(event, Event::PipePanels(panels) if panels[0].accepted),
    );
    harness.stop();
}

#[test]
fn an_image_is_decoded_on_the_worker() {
    let rig = rig(Vec::new(), AutonomyLevel::Balanced, Vec::new());
    let picture = RgbaImage::from_pixel(2, 2, Rgba([9, 9, 9, 255]));
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, ImageFormat::Png).unwrap();
    std::fs::write(rig.project.root.join("logo.png"), bytes.into_inner()).unwrap();
    let mut harness = rig.start();
    harness.send(Command::Pipe(PipeCommand::DecodeImage {
        panel: "brand".to_owned(),
        key: "logo".to_owned(),
        source: ImageSource::File("logo.png".to_owned()),
    }));
    let event = harness.next("the image", &|event| {
        matches!(event, Event::PipeImage { .. })
    });
    let Event::PipeImage { panel, key, image } = event else {
        unreachable!("waited for it")
    };
    assert_eq!((panel.as_str(), key.as_str()), ("brand", "logo"));
    let image = image.unwrap();
    assert_eq!((image.width, image.height), (2, 2));
    harness.stop();
}
