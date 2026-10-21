//! Landing a run's files as items, in the task's workspace.

use std::path::{Path, PathBuf};

use polywright_core::landing::Lander;
use polywright_core::task::{TaskDisposition, TaskLanding};
use polywright_core::{ItemId, TaskId};

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

const PNG: &[u8] = b"\x89PNG frame";

fn task() -> TaskId {
    TaskId("task_1".to_string())
}

/// A rig with the story, and the task's workspace open with the project's
/// records copied in, as a real workspace has them.
fn rig() -> (Unit, PathBuf) {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let workspace = rig.lander.open(&task()).unwrap();
    let store = FsStateStore::new(&workspace.dir);
    std::fs::create_dir_all(store.dir()).unwrap();
    let mut opening = rig
        .store
        .inner
        .load_item(&key("shot/opening"))
        .unwrap()
        .unwrap();
    opening
        .parts
        .push(part("frame", "art/shots/old.png", "image/png", b"old"));
    store.save_item(&opening).unwrap();
    rig.lander.set_changes(&task(), Vec::new());
    (rig.unit(), workspace.dir)
}

fn plan(produces: &[(&str, Option<&str>)], target: Option<&str>) -> ItemPlan {
    ItemPlan {
        agent: "storyboard-artist".to_string(),
        produces: produces
            .iter()
            .map(|(id, slot)| KindRef {
                kind: kind(id),
                slot: slot.map(str::to_string),
            })
            .collect(),
        from: vec![key("character/mira")],
        target: target.map(key),
        prompt: "Draw it".to_string(),
    }
}

fn record(plan: ItemPlan) -> TaskRecord {
    TaskRecord {
        id: task(),
        conversation: None,
        specialist: plan.agent.clone(),
        title: "Draw the opening!".to_string(),
        instructions: plan.prompt.clone(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: Some("run_1".to_string()),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: Some(TaskLanding {
            items: Some(plan),
            ..TaskLanding::default()
        }),
        resolves: None,
    }
}

fn output(name: &str, path: &str, mime: &str) -> RunOutput {
    RunOutput {
        name: name.to_string(),
        path: path.to_string(),
        mime: mime.to_string(),
        sha256: None,
        size: None,
    }
}

fn result(outputs: Vec<RunOutput>) -> TaskResult {
    TaskResult {
        outputs,
        ..TaskResult::default()
    }
}

fn keep(unit: &Unit, record: &TaskRecord, outputs: Vec<RunOutput>) -> Vec<String> {
    let mut result = result(outputs);
    unit.service
        .keep_outputs(record, &TaskStatus::Succeeded, &mut result);
    result.notes
}

fn saved(dir: &Path, text: &str) -> Option<ItemRecord> {
    FsStateStore::new(dir).load_item(&key(text)).unwrap()
}

#[test]
fn a_frame_fills_its_target_where_the_kind_keeps_its_files() {
    let (unit, dir) = rig();
    std::fs::write(dir.join("image-1.png"), PNG).unwrap();
    unit.rig.lander.set_changes(
        &task(),
        vec![
            FileChange::Added("image-1.png".to_string()),
            FileChange::Modified("index.html".to_string()),
        ],
    );
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let record = record(plan(&[("shot", Some("frame"))], Some("shot/opening")));
    let notes = keep(
        &unit,
        &record,
        vec![
            output("notes", "notes.md", "text/markdown"),
            output("odd", "odd", "not a type"),
            output("frame", "image-1.png", "image/png"),
        ],
    );
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(
        std::fs::read(dir.join("art/shots/opening-frame.png")).unwrap(),
        PNG
    );
    assert!(!dir.join("image-1.png").exists(), "moved");
    let item = saved(&dir, "shot/opening").unwrap();
    assert_eq!(item.fields["title"], "The opening", "kept what it had");
    assert_eq!(item.parts.len(), 1, "the old frame is replaced");
    assert_eq!(item.parts[0].path.as_str(), "art/shots/opening-frame.png");
    assert_eq!(item.parts[0].blob.mime_type.as_str(), "image/png");
    assert_eq!(
        item.provenance,
        Some(Provenance {
            agent: Some("storyboard-artist".to_string()),
            task: Some(task()),
            from: vec![key("character/mira")],
            prompt: Some("Draw it".to_string()),
        })
    );
    assert!(item.created.is_some() && item.updated.is_some());
    assert!(unit.rig.backend.calls().contains(
        &polywright_backend::fake::FakeBackendCall::RunFile {
            run_id: "run_1".to_string(),
            file: RunFile::Artifact("frame".to_string()),
        }
    ));
}

#[test]
fn without_a_target_a_new_item_is_named_after_the_task() {
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let record = record(plan(&[("location", None)], Some("shot/opening")));
    let frame = || vec![output("plate", "out/plate.png", "image/png")];
    assert_eq!(keep(&unit, &record, frame()), Vec::<String>::new());
    let first = saved(&dir, "location/draw-the-opening").unwrap();
    assert_eq!(
        first.parts[0].path.as_str(),
        "location/draw-the-opening-plate.png"
    );
    assert_eq!(keep(&unit, &record, frame()), Vec::<String>::new());
    assert!(
        saved(&dir, "location/draw-the-opening-2").is_some(),
        "the name was taken"
    );
    // The file stays where the run wrote it when the task didn't add it.
    assert!(!dir.join("out/plate.png").exists());
}

#[test]
fn an_item_that_breaks_its_kind_lands_its_files_but_no_record() {
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let record = record(plan(&[("shot", None)], Some("shot/new")));
    let notes = keep(
        &unit,
        &record,
        vec![
            output("one", "one.png", "image/png"),
            output("two", "two.png", "image/png"),
        ],
    );
    assert_eq!(
        notes,
        vec![
            "shot/new wasn't recorded as an item, though its files landed: its part \"frame\" \
              holds 2 files but takes one."
                .to_string()
        ]
    );
    assert!(dir.join("art/shots/new-frame.png").exists());
    assert_eq!(saved(&dir, "shot/new"), None);
}

#[test]
fn nothing_lands_without_a_plan_a_run_a_workspace_or_success() {
    let (unit, dir) = rig();
    let planned = record(plan(&[("shot", None)], None));
    let outputs = vec![output("frame", "f.png", "image/png")];
    let mut result = result(outputs);
    let failed = TaskStatus::Failed {
        message: "no".to_string(),
    };
    unit.service.keep_outputs(&planned, &failed, &mut result);
    let mut unplanned = planned.clone();
    unplanned.landing = None;
    unit.service
        .keep_outputs(&unplanned, &TaskStatus::Succeeded, &mut result);
    let mut no_run = planned.clone();
    no_run.run_id = None;
    unit.service
        .keep_outputs(&no_run, &TaskStatus::Succeeded, &mut result);
    let mut elsewhere = planned.clone();
    elsewhere.id = TaskId("task_9".to_string());
    unit.service
        .keep_outputs(&elsewhere, &TaskStatus::Succeeded, &mut result);
    assert_eq!(result.notes, Vec::<String>::new());
    assert!(!dir.join("art").exists());
    assert!(unit.rig.backend.calls().is_empty());
}

#[test]
fn what_goes_wrong_is_a_note_on_the_result() {
    let (unit, dir) = rig();
    let record = record(plan(&[("shot", Some("frame"))], Some("shot/opening")));
    let frame = || vec![output("frame", "image-1.png", "image/png")];
    // It can't be fetched.
    let notes = keep(&unit, &record, frame());
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].starts_with("\"frame\" wasn't kept: PolyWright couldn't fetch it: "),
        "{notes:?}"
    );
    // It can't be moved from where the run wrote it.
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    unit.rig
        .lander
        .set_changes(&task(), vec![FileChange::Added("image-1.png".to_string())]);
    let notes = keep(&unit, &record, frame());
    assert!(notes[0].contains("couldn't move image-1.png"), "{notes:?}");
    unit.rig.lander.set_changes(&task(), Vec::new());
    // It can't be written.
    std::fs::remove_dir_all(dir.join("art")).unwrap();
    std::fs::write(dir.join("art"), b"in the way").unwrap();
    let notes = keep(&unit, &record, frame());
    assert!(
        notes[0].contains("couldn't write art/shots/opening-frame.png"),
        "{notes:?}"
    );
    std::fs::remove_file(dir.join("art")).unwrap();
    // Its item's record can't be read.
    let opening = dir.join(".polywright/items/shot/opening.toml");
    std::fs::write(&opening, b"not = [toml").unwrap();
    let notes = keep(&unit, &record, frame());
    assert!(
        notes[0].starts_with("PolyWright couldn't read shot/opening"),
        "{notes:?}"
    );
    // Its item's record can't be written.
    std::fs::remove_dir_all(dir.join(".polywright")).unwrap();
    let notes = keep(&unit, &record, frame());
    assert!(
        notes[0].starts_with("PolyWright couldn't record shot/opening"),
        "{notes:?}"
    );
    // The workspace's changes can't be read.
    unit.rig.lander.fail("changes");
    let notes = keep(&unit, &record, frame());
    assert!(
        notes[0].starts_with("PolyWright couldn't read what the task added"),
        "{notes:?}"
    );
    unit.rig.lander.clear("changes");
    // The project's kinds can't be read.
    unit.rig.store.fail.set("load_kinds");
    let notes = keep(&unit, &record, frame());
    assert!(
        notes[0].starts_with("PolyWright couldn't read this project's kinds"),
        "{notes:?}"
    );
}

#[test]
fn a_new_item_whose_names_are_all_unreadable_gets_a_generated_id() {
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    std::fs::write(dir.join(".polywright/items/location"), b"a file").unwrap();
    let record = record(plan(&[("location", None)], None));
    let notes = keep(&unit, &record, vec![output("plate", "p.png", "image/png")]);
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].starts_with("PolyWright couldn't read location/item_"),
        "{notes:?}"
    );
}

#[test]
fn a_type_with_no_extension_or_a_bad_one_is_handled() {
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let record = record(plan(&[("location", None)], Some("location/dock")));
    let odd = vec![output("plate", "p", "image/x-polywright-odd")];
    assert_eq!(keep(&unit, &record, odd), Vec::<String>::new());
    assert!(dir.join("location/dock-plate.bin").exists());
    let rows: toml::Table =
        toml::from_str("[\"image/x-polywright-odd\"]\nextensions = [\"a/../b\"]\n").unwrap();
    unit.rig.store.inner.save_mime_rows(&rows).unwrap();
    let odd = vec![output("plate", "p", "image/x-polywright-odd")];
    let notes = keep(&unit, &record, odd);
    assert!(notes[0].starts_with("\"plate\" wasn't kept: "), "{notes:?}");
}

#[test]
fn a_title_becomes_an_item_id() {
    assert_eq!(slug("Draw the Opening!"), "draw-the-opening");
    assert_eq!(slug("  ...  "), "item");
    let long = "word ".repeat(20);
    let id = slug(&long);
    assert!(id.len() <= 48 && id.starts_with("word-word"), "{id}");
    assert_eq!(slug(&"x".repeat(60)), "item");
    assert_eq!(ItemId(slug("a")).0, "a");
}

/// A two-pixel picture, as `format`.
fn picture(format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(2, 1)
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

/// The story with a `still` kind whose one slot keeps only `accepts`.
fn still_rig(accepts: &str) -> (Unit, PathBuf) {
    let (unit, dir) = rig();
    let text = format!(
        "id = \"still\"\nname = \"Still\"\n[[parts]]\nname = \"frame\"\naccepts = [\"{accepts}\"]\n"
    );
    unit.rig
        .store
        .inner
        .save_kind(&toml::from_str(&text).unwrap())
        .unwrap();
    (unit, dir)
}

#[test]
fn a_picture_in_a_format_its_slot_does_not_keep_is_redrawn_in_one_it_does() {
    for (accepts, ext, format) in [
        ("image/png", "png", image::ImageFormat::Png),
        ("image/jpeg", "jpg", image::ImageFormat::Jpeg),
    ] {
        let (unit, dir) = still_rig(accepts);
        // Meta's image model answers WebP.
        let webp = picture(image::ImageFormat::WebP);
        unit.rig.backend.inner.on_run_file(Ok(webp));
        let record = record(plan(&[("still", None)], None));
        let made = vec![output("frame", "image-1.webp", "image/webp")];
        assert_eq!(keep(&unit, &record, made), Vec::<String>::new());
        let item = saved(&dir, "still/draw-the-opening").unwrap();
        assert_eq!(item.parts[0].blob.mime_type.as_str(), accepts);
        let path = item.parts[0].path.as_str().to_string();
        assert!(path.ends_with(&format!(".{ext}")), "{path}");
        let bytes = std::fs::read(dir.join(&path)).unwrap();
        assert_eq!(image::guess_format(&bytes).unwrap(), format);
    }
}

#[test]
fn a_picture_that_cannot_be_read_is_not_kept_and_other_types_are_not_redrawn() {
    let (unit, dir) = still_rig("image/png");
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(b"not a picture".to_vec()));
    let record = record(plan(&[("still", None)], None));
    let notes = keep(
        &unit,
        &record,
        vec![output("frame", "f.webp", "image/webp")],
    );
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("\"frame\" wasn't kept: PolyWright couldn't make it image/png: "),
        "{notes:?}"
    );
    // A clip has no other format to be redrawn in.
    let clip = vec![output("frame", "c.webm", "video/webm")];
    assert_eq!(keep(&unit, &record, clip), Vec::<String>::new());
    let item = saved(&dir, "still/draw-the-opening").unwrap();
    assert!(item.parts.is_empty(), "{item:?}");
}
