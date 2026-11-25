//! Landing a run's files as items, in the task's workspace.

use polywright_context::testing::Seed;
use std::path::{Path, PathBuf};

use polywright_core::landing::{FileChange, Lander};
use polywright_core::task::{TaskDisposition, TaskLanding};
use polywright_core::{ItemId, TaskId};

use super::naming::{fill_title, titled};
use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n frame";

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
    rig.store.inner.save_item(&opening).unwrap();
    rig.lander.set_changes(&task(), Vec::new());
    (rig.unit(), workspace.dir)
}

fn plan(produces: &[(&str, Option<&str>)], target: Option<&str>) -> ItemPlan {
    ItemPlan {
        repairing: None,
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
        slot: None,
        count: None,
        prompt: "Draw it".to_string(),
        animation: None,
        pieces: None,
        makes: Vec::new(),
        passed_over: None,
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
        created_at: Timestamp::now(),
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
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

fn output(name: &str, path: &str, mime: &str) -> RunOutput {
    RunOutput {
        name: name.to_string(),
        path: path.to_string(),
        mime: mime.to_string(),
        sha256: None,
        size: None,
        part: false,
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
    made(dir).load_item(&key(text)).unwrap()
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
            ..Provenance::default()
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
fn fewer_files_than_were_asked_for_are_reported_short() {
    // Six tiles asked for, one made: it lands, and is said to be short.
    let (unit, _) = rig();
    let mut tiles = plan(&[("shot", Some("boards"))], Some("shot/opening"));
    tiles.slot = Some("boards".to_string());
    tiles.count = Some(6);
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let made = vec![output("tiles", "tiles.png", "image/png")];
    let mut result = result(made.clone());
    unit.service
        .keep_outputs(&record(tiles.clone()), &TaskStatus::Succeeded, &mut result)
        .say(&TaskStatus::Succeeded, &mut result);
    let short = "Short: 1 of the 6 files asked for shot/opening's boards were made. Ask for the \
                 rest again, one piece a file.";
    assert_eq!(result.notes, [short]);
    assert!(result.summary.ends_with(short), "{}", result.summary);
    // All of them, or none counted, is nothing to say.
    let (unit, _) = rig();
    tiles.count = Some(1);
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    assert_eq!(
        keep(&unit, &record(tiles.clone()), made.clone()),
        Vec::<String>::new()
    );
    assert_eq!(short_of(&tiles, 0), None);
    tiles.count = None;
    assert_eq!(short_of(&tiles, 1), None);
    tiles.count = Some(6);
    tiles.slot = None;
    assert_eq!(short_of(&tiles, 1), None);
    tiles.slot = Some("boards".to_string());
    tiles.target = None;
    assert_eq!(short_of(&tiles, 1), None);
}

/// What [`short`] says of `plan` with `aimed` files landed.
fn short_of(plan: &ItemPlan, aimed: u32) -> Option<String> {
    super::short(plan, aimed)
}

#[test]
fn files_for_a_slot_that_holds_many_each_land_under_a_name_of_their_own() {
    // A level's far and mid parallax layers, drawn by two tasks side by
    // side into one slot whose layout numbers nothing: each lands, and
    // neither overwrites the other.
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let mut boards = plan(&[("shot", Some("boards"))], Some("shot/opening"));
    boards.slot = Some("boards".to_string());
    let far = record(boards.clone());
    let made = |name: &str| vec![output(name, &format!("{name}.png"), "image/png")];
    assert_eq!(keep(&unit, &far, made("far")), Vec::<String>::new());
    let paths = |dir: &Path| -> Vec<String> {
        let item = saved(dir, "shot/opening").unwrap();
        let boards = item.parts.iter().filter(|part| part.slot == "boards");
        boards.map(|part| part.path.as_str().to_owned()).collect()
    };
    // Numbered from the first, so the slot's files read in order.
    assert_eq!(paths(&dir), ["art/shots/opening-boards-1.png"]);
    // The second task's workspace was opened before the first landed.
    let second = TaskId("task_2".to_string());
    let workspace = unit.rig.lander.open(&second).unwrap();
    let store = FsStateStore::new(&workspace.dir);
    std::fs::create_dir_all(store.dir()).unwrap();
    let opening = unit.rig.store.inner.load_item(&key("shot/opening"));
    store.save_item(&opening.unwrap().unwrap()).unwrap();
    unit.rig.lander.set_changes(&second, Vec::new());
    let mut mid = record(boards.clone());
    mid.id = second;
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    assert_eq!(keep(&unit, &mid, made("mid")), Vec::<String>::new());
    assert_eq!(paths(&workspace.dir), ["art/shots/opening-boards-2.png"]);
    // A file the project holds already is numbered past, and one run's
    // two files take a name each.
    let (unit, dir) = rig();
    let root = &unit.rig.project.root;
    std::fs::create_dir_all(root.join("art/shots")).unwrap();
    std::fs::write(root.join("art/shots/opening-boards-1.png"), PNG).unwrap();
    for _ in 0..2 {
        unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    }
    let both = vec![
        output("near", "near.png", "image/png"),
        output("sky", "sky.png", "image/png"),
    ];
    assert_eq!(keep(&unit, &far, both), Vec::<String>::new());
    assert_eq!(
        paths(&dir),
        [
            "art/shots/opening-boards-2.png",
            "art/shots/opening-boards-3.png"
        ]
    );
}

#[test]
fn without_a_target_a_new_item_is_named_after_its_file() {
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let record = record(plan(&[("location", None)], Some("shot/opening")));
    let frame = || vec![output("plate", "out/plate.png", "image/png")];
    assert_eq!(keep(&unit, &record, frame()), Vec::<String>::new());
    let first = saved(&dir, "location/plate").unwrap();
    assert_eq!(first.parts[0].path.as_str(), "location/plate-plate.png");
    assert_eq!(keep(&unit, &record, frame()), Vec::<String>::new());
    assert!(
        saved(&dir, "location/plate-2").is_some(),
        "the name was taken"
    );
    // The file stays where the run wrote it when the task didn't add it.
    assert!(!dir.join("out/plate.png").exists());
}

#[test]
fn the_summary_says_what_the_project_keeps_after_what_the_run_made() {
    let (unit, _dir) = rig();
    let mut png = Vec::new();
    image::RgbaImage::new(3, 2)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    unit.rig.backend.inner.on_run_file(Ok(png));
    let record = record(plan(&[("location", None)], None));
    let mut said = TaskResult {
        summary: " Produced plate (image/webp, 59 KB). ".to_string(),
        ..result(vec![output("plate", "out/plate.png", "image/png")])
    };
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut said);
    // A task that failed after all kept nothing, and says nothing was.
    let mut failed = said.clone();
    let lost = TaskStatus::Failed {
        message: "its own check failed".to_string(),
    };
    Kept {
        missing: None,
        lines: kept.lines.clone(),
        checked: Checked::default(),
    }
    .say(&lost, &mut failed);
    assert_eq!(failed.summary, said.summary);
    kept.say(&TaskStatus::Succeeded, &mut said);
    assert_eq!(
        said.summary,
        "Produced plate (image/webp, 59 KB).\n\nKept as location/plate: \
         location/plate-plate.png (image/png, 3x2)."
    );
    // With nothing said, what is kept is the summary; a file whose size
    // can't be read says none.
    let (unit, _dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let mut quiet = result(vec![output("dock", "dock.png", "image/png")]);
    unit.service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut quiet)
        .say(&TaskStatus::Succeeded, &mut quiet);
    assert_eq!(
        quiet.summary,
        "Kept as location/dock: location/dock-plate.png (image/png)."
    );
}

#[test]
fn a_slot_that_keeps_one_file_keeps_the_first_the_run_made_and_its_item_is_recorded() {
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
            "\"two\" wasn't kept: shot/new's frame keeps one file, and an earlier one of this \
             run fills it."
                .to_string()
        ]
    );
    assert!(dir.join("art/shots/new-frame.png").exists());
    let new = saved(&dir, "shot/new").unwrap();
    let slots: Vec<&str> = new.parts.iter().map(|part| part.slot.as_str()).collect();
    assert_eq!(slots, ["frame"]);
}

#[test]
fn a_targeted_still_attaches_to_its_item_s_slot_and_another_kind_s_picture_stays_out() {
    // One painter makes a location's plate and a still's frame, and its run
    // hands back both, each named for its slot, whichever the task is for:
    // the task aimed at the location keeps the plate, attached to it.
    let (unit, dir) = still_rig("image/*");
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let both = [("location", Some("plate")), ("still", Some("frame"))];
    let made = vec![
        output("plate", "image-1.png", "image/png"),
        output("frame", "image-1.png", "image/png"),
    ];
    let aimed = record(plan(&both, Some("location/dock")));
    assert_eq!(keep(&unit, &aimed, made.clone()), Vec::<String>::new());
    let dock = saved(&dir, "location/dock").unwrap();
    let parts: Vec<(&str, &str)> = dock
        .parts
        .iter()
        .map(|part| (part.slot.as_str(), part.path.as_str()))
        .collect();
    assert_eq!(parts, [("plate", "location/dock-plate.png")]);
    assert!(saved(&dir, "still/frame").is_none());
    // A dispatch that names the slot it fills keeps that slot's file
    // alone, even before one the run named for no slot.
    let mut named = plan(&both, Some("still/gate"));
    named.slot = Some("frame".to_string());
    let made = vec![
        output("plate", "a.png", "image/png"),
        output("image-2", "b.png", "image/png"),
    ];
    assert_eq!(keep(&unit, &record(named), made), Vec::<String>::new());
    let gate = saved(&dir, "still/gate").unwrap();
    assert_eq!(gate.parts.len(), 1);
    assert_eq!(gate.parts[0].slot, "frame");
}

#[test]
fn what_a_plan_expects_is_its_slot_s_media_or_its_target_s_named_slots() {
    let (unit, _dir) = rig();
    let (catalog, registry) = unit.service.kinds().unwrap();
    let expects = |plan: &ItemPlan| expected(plan, &catalog, &registry);
    // No target: nothing, whatever it makes.
    assert!(expects(&plan(&[("shot", Some("frame"))], None)).is_empty());
    // A target its agent names a slot of: what that slot takes.
    let both = [("location", Some("plate")), ("shot", None)];
    assert_eq!(expects(&plan(&both, Some("location/dock"))), ["image/*"]);
    // Its kind named without a slot: it may write only text.
    assert!(expects(&plan(&both, Some("shot/opening"))).is_empty());
    // The slot the dispatch named, whatever the agent says.
    let mut one = plan(&both, Some("shot/opening"));
    one.slot = Some("frame".to_string());
    assert_eq!(expects(&one), ["image/*"]);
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
fn a_plan_that_makes_media_and_landed_none_says_what_is_missing() {
    let (unit, _dir) = rig();
    let mut making = plan(&[("location", Some("plate")), ("shot", None)], None);
    making.makes = vec!["image/*".to_string()];
    let making = record(making);
    let mut said = result(vec![output("notes", "notes.md", "text/markdown")]);
    let missing = unit
        .service
        .keep_outputs(&making, &TaskStatus::Succeeded, &mut said);
    assert_eq!(
        missing.missing.as_deref(),
        Some(
            "Nothing landed: none of the 1 files the run handed back was kept for a \
             location's plate, a shot, which takes image/*. The task's notes say why."
        )
    );
    // A plan that makes nothing owes nothing.
    let quiet = record(plan(&[("location", None)], None));
    let mut said = result(Vec::new());
    let owed = unit
        .service
        .keep_outputs(&quiet, &TaskStatus::Succeeded, &mut said);
    assert_eq!(owed.missing, None);
}

#[test]
fn a_file_fills_the_kind_of_the_item_the_dispatch_named_first() {
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let record = record(plan(
        &[("location", Some("plate")), ("shot", Some("frame"))],
        Some("shot/opening"),
    ));
    let notes = keep(&unit, &record, vec![output("frame", "f.png", "image/png")]);
    assert_eq!(notes, Vec::<String>::new());
    assert!(dir.join("art/shots/opening-frame.png").exists());
    assert!(saved(&dir, "location/frame").is_none());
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
    // Its item's record can't be read (and the run has staged none).
    let staged = polywright_context::stage::staged_dir(&unit.service.project.root);
    std::fs::remove_dir_all(staged.join("task_1")).unwrap();
    unit.rig.store.fail.set("load_item");
    let notes = keep(&unit, &record, frame());
    unit.rig.store.fail.clear("load_item");
    assert!(
        notes
            .first()
            .is_some_and(|note| note.starts_with("PolyWright couldn't read shot/opening")),
        "{notes:?}"
    );
    // Nor can what the run staged.
    let run_dir = staged.join("task_1");
    std::fs::create_dir_all(run_dir.join("proposals.jsonl")).unwrap();
    let notes = keep(&unit, &record, frame());
    assert!(
        notes
            .first()
            .is_some_and(|note| note.starts_with("PolyWright couldn't read shot/opening")),
        "{notes:?}"
    );
    std::fs::remove_dir_all(&run_dir).unwrap();
    // Its item's record can't be staged.
    std::fs::remove_dir_all(dir.join(".polywright")).unwrap();
    block_staged(&unit, "task_1");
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
    unit.rig.backend.inner.on_run_file(Ok(png()));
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
        let item = saved(&dir, "still/frame").unwrap();
        assert_eq!(item.parts[0].blob.mime_type.as_str(), accepts);
        let path = item.parts[0].path.as_str().to_string();
        assert!(path.ends_with(&format!(".{ext}")), "{path}");
        let bytes = std::fs::read(dir.join(&path)).unwrap();
        assert_eq!(image::guess_format(&bytes).unwrap(), format);
    }
}

#[test]
fn bytes_that_are_not_the_picture_the_run_said_are_refused_and_other_types_are_not_redrawn() {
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
    // A redraw that fails is never swallowed: the file is not kept, and
    // the note says why.
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("\"frame\" wasn't kept: PolyWright couldn't make it image/png"),
        "{notes:?}"
    );
    assert!(saved(&dir, "still/frame").is_none_or(|item| item.parts.is_empty()));
    // A clip has no other format to be redrawn in.
    let clip = vec![output("frame", "c.webm", "video/webm")];
    assert_eq!(keep(&unit, &record, clip), Vec::<String>::new());
    assert!(
        saved(&dir, "still/frame").is_none_or(|item| item.parts.is_empty()),
        "the clip took no part"
    );
}

/// A task titled `title` asked for `prompt`, whose `outputs` land as new
/// `location` items (one `plate` each) or `shot` items (many `boards`);
/// the ids of the items it made.
fn named(title: &str, prompt: &str, kind: &str, outputs: &[&str]) -> Vec<String> {
    named_in(title, prompt, (kind, None), outputs)
}

/// [`named`], filling `slot` of the kind.
fn named_in(
    title: &str,
    prompt: &str,
    (kind, slot): (&str, Option<&str>),
    outputs: &[&str],
) -> Vec<String> {
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let mut plan = plan(&[(kind, slot)], None);
    plan.prompt = prompt.to_string();
    let mut record = record(plan);
    record.title = title.to_string();
    let outputs: Vec<RunOutput> = outputs
        .iter()
        .map(|name| output(name, &format!("out/{name}"), "image/png"))
        .collect();
    assert_eq!(keep(&unit, &record, outputs), Vec::<String>::new());
    let items = made(&dir)
        .load_items(&crate::tests::kinds::kind(kind))
        .unwrap();
    let mut ids: Vec<String> = items
        .into_iter()
        .map(|item| item.id.0)
        .filter(|id| id != "opening")
        .collect();
    ids.sort();
    ids
}

#[test]
fn a_new_item_is_named_after_what_it_is_never_the_button_that_made_it() {
    // The file's own name.
    assert_eq!(
        named(
            "Generate sprites",
            "x",
            "location",
            &["bat-enemy-sprite-image.webp"]
        ),
        ["bat-enemy-sprite"]
    );
    // A file named for the button, or for nothing, gives way to the kind:
    // never to words read out of the request.
    for file in [
        "generate-sprites-image.png",
        "generate-sprites.png",
        "image-1.png",
        "output",
    ] {
        assert_eq!(
            named(
                "Generate sprites",
                "Draw a green slime enemy, facing left. Pixel art.",
                "location",
                &[file]
            ),
            ["location"],
            "{file}"
        );
    }
    // And with neither, the kind.
    assert_eq!(
        named(
            "Generate sprites",
            "Please make it.",
            "location",
            &["image"]
        ),
        ["location"]
    );
    assert_eq!(
        named("Generate sprites", "...", "location", &["output-2.png"]),
        ["location"]
    );
}

#[test]
fn outputs_for_a_slot_that_holds_one_make_items_of_their_own() {
    let both = ["wizard.png", "bat.png"];
    assert_eq!(
        named("Generate sprites", "x", "location", &both),
        ["bat", "wizard"]
    );
    // A slot that holds many keeps them together, named after the first.
    let boards = ("shot", Some("boards"));
    assert_eq!(named_in("Generate sprites", "x", boards, &both), ["wizard"]);
    // The same name twice is numbered.
    assert_eq!(
        named(
            "Generate sprites",
            "x",
            "location",
            &["a/wizard.png", "b/wizard.png"]
        ),
        ["wizard", "wizard-2"]
    );
}

#[test]
fn an_agent_that_makes_two_kinds_fills_its_target_s_kind_not_whichever_takes_the_type() {
    // One illustrator paints a still's frame (PNG only) and locations'
    // plates (any picture); the run answers WebP, which a plate takes as
    // it is and a still only redrawn.
    let (unit, dir) = still_rig("image/png");
    let webp = picture(image::ImageFormat::WebP);
    unit.rig.backend.inner.on_run_file(Ok(webp.clone()));
    let both = [("location", Some("plate")), ("still", None)];
    let aimed = record(plan(&both, Some("still/sealed-gate")));
    let made = vec![output("dawn-ruins", "image-1.webp", "image/webp")];
    assert_eq!(keep(&unit, &aimed, made.clone()), Vec::<String>::new());
    let gate = saved(&dir, "still/sealed-gate").unwrap();
    assert_eq!(gate.parts[0].slot, "frame");
    assert_eq!(gate.parts[0].blob.mime_type.as_str(), "image/png");
    assert!(saved(&dir, "location/dawn-ruins").is_none());
    // With no target, the type decides: the plate takes it as it is.
    unit.rig.backend.inner.on_run_file(Ok(webp));
    let open = record(plan(&both, None));
    assert_eq!(keep(&unit, &open, made), Vec::<String>::new());
    assert!(saved(&dir, "location/dawn-ruins").is_some());
}

/// A slot of `sprite` items whose pictures are `image@1`s of `spec`.
fn sprite_rig(accepts: &str, spec: &str) -> (Unit, PathBuf) {
    let (unit, dir) = rig();
    let text = format!(
        "id = \"sprite\"\nname = \"Sprite\"\n[[parts]]\nname = \"frame\"\n\
         accepts = [\"{accepts}\"]\ncontract = \"image@1\"\nspec = {spec}\n"
    );
    unit.rig
        .store
        .inner
        .save_kind(&toml::from_str(&text).unwrap())
        .unwrap();
    (unit, dir)
}

const SLIME: &[u8] = include_bytes!("cutout/fixtures/slime-checkerboard.webp");

#[test]
fn a_picture_for_a_slot_with_rules_is_cut_out_and_scaled_as_png() {
    let spec = "{ width = 16, height = 16, alpha = true, pixel_art = true }";
    for accepts in ["image/*", "image/png"] {
        let (unit, dir) = sprite_rig(accepts, spec);
        unit.rig.backend.inner.on_run_file(Ok(SLIME.to_vec()));
        let record = record(plan(&[("sprite", None)], None));
        let made = vec![output("slime", "image-1.webp", "image/webp")];
        assert_eq!(keep(&unit, &record, made), Vec::<String>::new());
        let item = saved(&dir, "sprite/slime").unwrap();
        let part = &item.parts[0];
        assert_eq!(part.blob.mime_type.as_str(), "image/png");
        let bytes = std::fs::read(dir.join(part.path.as_str())).unwrap();
        let sprite = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(sprite.dimensions(), (16, 16));
        assert_eq!(sprite.get_pixel(0, 0)[3], 0, "the checkerboard is gone");
        assert_eq!(sprite.get_pixel(8, 10)[3], 255);
    }
}

#[test]
fn a_picture_that_cannot_be_made_to_fit_its_rules_is_refused_whatever_its_format() {
    let spec = "{ width = 4, height = 4, alpha = true }";
    // Bytes that aren't a picture.
    let (unit, dir) = sprite_rig("image/png", spec);
    let junk = record(plan(&[("sprite", None)], None));
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(b"not a picture".to_vec()));
    let notes = keep(&unit, &junk, vec![output("junk", "j.png", "image/png")]);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("\"junk\" wasn't kept: PolyWright couldn't make it image/png"),
        "{notes:?}"
    );
    assert!(saved(&dir, "sprite/junk").is_none_or(|item| item.parts.is_empty()));
    // A picture that is all background has nothing to cut out.
    let (unit, dir) = sprite_rig("image/png", spec);
    let blank = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        4,
        4,
        image::Rgba([255, 255, 255, 255]),
    ));
    let mut out = std::io::Cursor::new(Vec::new());
    blank.write_to(&mut out, image::ImageFormat::Png).unwrap();
    unit.rig.backend.inner.on_run_file(Ok(out.into_inner()));
    let first = record(plan(&[("sprite", None)], None));
    let made = vec![output("blank", "b.png", "image/png")];
    let notes = keep(&unit, &first, made);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("PolyWright couldn't make it fit its slot"),
        "{notes:?}"
    );
    assert!(saved(&dir, "sprite/blank").is_none_or(|item| item.parts.is_empty()));
    // A slot that keeps only JPEG is fitted as JPEG, which has no alpha,
    // so a see-through spec refuses what it keeps: the contract's verdict
    // on a kind that asks for both.
    let (unit, dir) = sprite_rig("image/jpeg", spec);
    unit.rig.backend.inner.on_run_file(Ok(SLIME.to_vec()));
    let again = record(plan(&[("sprite", None)], None));
    let made = vec![output("jpg", "j.webp", "image/webp")];
    let notes = keep(&unit, &again, made);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("expected a picture with a transparent background"),
        "{notes:?}"
    );
    assert!(saved(&dir, "sprite/jpg").is_none_or(|item| item.parts.is_empty()));
    // A slot that keeps neither PNG nor JPEG keeps its fitted picture as
    // PNG, which has alpha.
    let (unit, dir) = sprite_rig("image/webp", spec);
    unit.rig.backend.inner.on_run_file(Ok(SLIME.to_vec()));
    let webp = record(plan(&[("sprite", None)], None));
    let made = vec![output("slime", "s.webp", "image/webp")];
    assert_eq!(keep(&unit, &webp, made), Vec::<String>::new());
    let item = saved(&dir, "sprite/slime").unwrap();
    assert_eq!(item.parts[0].blob.mime_type.as_str(), "image/png");
    // Without the see-through rule, the fitted JPEG is kept.
    let (unit, dir) = sprite_rig("image/jpeg", "{ width = 4, height = 4 }");
    unit.rig.backend.inner.on_run_file(Ok(SLIME.to_vec()));
    let flat = record(plan(&[("sprite", None)], None));
    let made = vec![output("jpg", "j.webp", "image/webp")];
    assert_eq!(keep(&unit, &flat, made), Vec::<String>::new());
    let item = saved(&dir, "sprite/jpg").unwrap();
    assert_eq!(item.parts[0].blob.mime_type.as_str(), "image/jpeg");
    let bytes = std::fs::read(dir.join(item.parts[0].path.as_str())).unwrap();
    let kept = image::load_from_memory(&bytes).unwrap();
    assert_eq!((kept.width(), kept.height()), (4, 4));
}

#[test]
fn a_request_s_words_never_name_its_item() {
    let panel = "Make one new 32x32 transparent pixel-art sprite.";
    let none = "The panel names no items: make new ones.";
    let typed = format!("{panel}\n\na blue slime with a crown\n\n{none}");
    assert_eq!(
        named("Make a new entry", &typed, "location", &["image"]),
        ["location"]
    );
    // Nothing typed, the same.
    let bare = format!("{panel}\n\n{none}");
    assert_eq!(
        named("Make a new entry", &bare, "location", &["image"]),
        ["location"]
    );
    // A request that is only the kind of thing is the kind.
    assert_eq!(
        named(
            "Make a new entry",
            "Make one new entry.",
            "location",
            &["image"]
        ),
        ["location"]
    );
}

#[test]
fn a_new_item_s_title_or_name_field_is_filled_from_its_id() {
    // `shot` has a `title`.
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let mut drawn = plan(&[("shot", Some("frame"))], None);
    drawn.prompt = "Draw a blue slime".to_string();
    let notes = keep(
        &unit,
        &record(drawn),
        vec![output("blue-slime", "out/blue-slime.png", "image/png")],
    );
    assert_eq!(notes, Vec::<String>::new());
    let item = saved(&dir, "shot/blue-slime").unwrap();
    assert_eq!(item.fields["title"], "Blue slime");
    // A kind with a `name` field.
    let mob_kind = "id = \"mob\"\nname = \"Mob\"\nfields = { type = \"object\", properties = { name = \
                { type = \"string\" } } }\n[[parts]]\nname = \"frame\"\naccepts = [\"image/*\"]\n";
    unit.rig
        .store
        .inner
        .save_kind(&toml::from_str(mob_kind).unwrap())
        .unwrap();
    let mut asked = plan(&[("mob", None)], None);
    asked.prompt = "Draw a blue slime".to_string();
    keep(
        &unit,
        &record(asked),
        vec![output("blue-slime", "out/blue-slime.png", "image/png")],
    );
    let mob = saved(&dir, "mob/blue-slime").unwrap();
    assert_eq!(mob.fields["name"], "Blue slime");
    // A title already there stays, and an empty id has none to give.
    let (catalog, _) = unit.service.kinds().unwrap();
    let mut titled_already = ItemRecord::new(kind("mob"), ItemId("x".to_string()));
    titled_already.fields.insert("name".into(), "Mine".into());
    fill_title(&mut titled_already, &catalog);
    assert_eq!(titled_already.fields["name"], "Mine");
    assert_eq!(titled(""), "");
}

#[test]
fn the_one_file_a_named_slot_takes_lands_there_whatever_the_run_called_it() {
    // The frost-shard icon task: the dispatch named the icon slot, and the
    // run's one picture was named `sprite`, another kind's slot.
    let (unit, dir) = still_rig("image/*");
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let both = [("location", Some("plate")), ("still", Some("frame"))];
    let mut named = plan(&both, Some("still/gate"));
    named.slot = Some("frame".to_string());
    let made = vec![
        output("notes", "notes.md", "text/markdown"),
        output("plate", "a.png", "image/png"),
    ];
    assert_eq!(
        keep(&unit, &record(named.clone()), made),
        Vec::<String>::new()
    );
    let gate = saved(&dir, "still/gate").unwrap();
    assert_eq!(gate.parts.len(), 1);
    assert_eq!(gate.parts[0].slot, "frame");
    // A run that kept nothing says why, file by file, as its failure says
    // the notes do.
    let mut expects = named;
    expects.makes = vec!["image/*".to_string()];
    let mut result = result(vec![
        output("plate", "a.png", "image/png"),
        output("plate", "b.png", "image/png"),
        output("clip", "c.webm", "video/webm"),
    ]);
    let failed = unit
        .service
        .keep_outputs(&record(expects), &TaskStatus::Succeeded, &mut result);
    assert!(failed.missing.unwrap().contains("The task's notes say why"));
    assert_eq!(
        result.notes,
        [
            "\"plate\" wasn't kept: it is named for the plate slot, and this task fills \
             still/gate's frame.",
            "\"plate\" wasn't kept: it is named for the plate slot, and this task fills \
             still/gate's frame.",
            "\"clip\" wasn't kept: it is video/webm, and nothing this task fills \
             (still/gate's frame) takes that.",
        ]
    );
    // Aimed at an item with no slot named, or at none, it says so too.
    let mut result = result_of(vec![output("clip", "c.webm", "video/webm")]);
    let mut loose = plan(&both, Some("still/gate"));
    loose.makes = vec!["image/*".to_string()];
    unit.service
        .keep_outputs(&record(loose.clone()), &TaskStatus::Succeeded, &mut result);
    assert!(result.notes[0].ends_with("nothing this task fills (still/gate) takes that."));
    loose.target = None;
    let mut result = result_of(vec![output("clip", "c.webm", "video/webm")]);
    unit.service
        .keep_outputs(&record(loose), &TaskStatus::Succeeded, &mut result);
    assert!(
        result.notes[0].contains("(the kinds this agent makes)"),
        "{:?}",
        result.notes
    );
}

#[test]
fn a_slot_that_holds_many_with_a_type_whose_extension_makes_no_path_says_so() {
    let (unit, _dir) = rig();
    let rows: toml::Table =
        toml::from_str("[\"image/x-polywright-odd\"]\nextensions = [\"a/../b\"]\n").unwrap();
    unit.rig.store.inner.save_mime_rows(&rows).unwrap();
    unit.rig.backend.inner.on_run_file(Ok(png()));
    let mut boards = plan(&[("shot", Some("boards"))], Some("shot/opening"));
    boards.slot = Some("boards".to_string());
    let notes = keep(
        &unit,
        &record(boards),
        vec![output("far", "far", "image/x-polywright-odd")],
    );
    assert!(notes[0].starts_with("\"far\" wasn't kept: "), "{notes:?}");
}

fn result_of(outputs: Vec<RunOutput>) -> TaskResult {
    result(outputs)
}

#[test]
fn an_item_that_holds_its_first_file_under_the_bare_name_keeps_that_scheme() {
    // Landed before pieces were numbered from 1: its next file is `-2`.
    let (unit, dir) = rig();
    let mut opening = item("shot/opening");
    opening.parts.push(part(
        "boards",
        "art/shots/opening-boards.png",
        "image/png",
        PNG,
    ));
    unit.rig.store.inner.save_item(&opening).unwrap();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let mut boards = plan(&[("shot", Some("boards"))], Some("shot/opening"));
    boards.slot = Some("boards".to_string());
    let notes = keep(
        &unit,
        &record(boards),
        vec![output("far", "far.png", "image/png")],
    );
    assert_eq!(notes, Vec::<String>::new());
    let item = saved(&dir, "shot/opening").unwrap();
    let paths: Vec<&str> = item.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "art/shots/opening-boards.png",
            "art/shots/opening-boards-2.png"
        ]
    );
}

#[test]
fn a_slot_whose_every_name_is_taken_says_so() {
    let (unit, _dir) = rig();
    let shots = unit.rig.project.root.join("art/shots");
    std::fs::create_dir_all(&shots).unwrap();
    for n in 1..=MAX_TRIES {
        std::fs::write(shots.join(format!("opening-boards-{n}.png")), PNG).unwrap();
    }
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let mut boards = plan(&[("shot", Some("boards"))], Some("shot/opening"));
    boards.slot = Some("boards".to_string());
    let notes = keep(
        &unit,
        &record(boards),
        vec![output("far", "far.png", "image/png")],
    );
    assert!(
        notes.iter().any(|note| note.contains("has no name left")),
        "{notes:?}"
    );
}

#[test]
fn a_type_that_doesnt_parse_fits_no_slot() {
    let slot: PartSlot =
        serde_json::from_value(serde_json::json!({"name": "art", "accepts": ["image/*"]})).unwrap();
    assert!(!takes(&slot, "not a type"));
    assert!(takes(&slot, "image/png"));
    // A picture is also taken where it can be redrawn to fit; nothing else is.
    let jpeg: PartSlot =
        serde_json::from_value(serde_json::json!({"name": "art", "accepts": ["image/jpeg"]}))
            .unwrap();
    let sound: PartSlot =
        serde_json::from_value(serde_json::json!({"name": "art", "accepts": ["audio/*"]})).unwrap();
    assert!(takes(&jpeg, "image/webp"));
    assert!(!takes(&sound, "image/webp"));
    assert!(!takes(&sound, "video/webm"));
}

#[test]
fn a_slot_the_target_s_kind_lacks_is_never_filled() {
    let (unit, dir) = rig();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let mut plan = plan(&[("shot", None)], Some("shot/opening"));
    plan.slot = Some("poster".to_string());
    keep(
        &unit,
        &record(plan),
        vec![output("far", "far.png", "image/png")],
    );
    let opening = saved(&dir, "shot/opening").unwrap();
    assert!(opening.parts.iter().all(|part| part.slot != "poster"));
}

#[test]
fn what_a_task_made_only_to_check_its_work_never_lands() {
    // Live run 7's coder left structural_checks.py in the project's root.
    let (unit, dir) = rig();
    let scratch = dir.join(polywright_core::landing::SCRATCH);
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(scratch.join("structural_checks.py"), "print('ok')").unwrap();
    std::fs::write(dir.join("kept.gd"), "extends Node").unwrap();
    let mut task = record(plan(&[("shot", None)], None));
    unit.service.clear_scratch(&task);
    assert!(!scratch.exists());
    assert!(dir.join("kept.gd").exists());
    // Gone already, or no workspace at all, is as good as removed.
    unit.service.clear_scratch(&task);
    task.id = polywright_core::TaskId("task_none".to_string());
    unit.service.clear_scratch(&task);
}

#[test]
fn a_whole_tile_sheet_a_model_hands_back_is_never_kept() {
    // Live run 14: the model drew the tile set as one 4646x468 strip, and it
    // landed as the sheet every reader then sliced into 1536 "tiles".
    let (unit, dir) = rig();
    let text = "id = \"sprite\"\nname = \"Sprite\"\n[[parts]]\nname = \"frame\"\n\
                accepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\nspec = { tile_size = 16 }\n";
    unit.rig
        .store
        .inner
        .save_kind(&toml::from_str(text).unwrap())
        .unwrap();
    unit.rig.backend.inner.on_run_file(Ok(PNG.to_vec()));
    let mut drawn = plan(&[("sprite", None)], None);
    drawn.makes = vec!["image/*".to_owned()];
    let strip = record(drawn);
    let notes = keep(&unit, &strip, vec![output("strip", "s.png", "image/png")]);
    assert!(
        notes
            .iter()
            .any(|note| note.contains("PolyWright packs from its tiles")),
        "{notes:?}"
    );
    let kept = saved(&dir, "sprite/strip").map(|item| item.parts.len());
    assert!(kept.is_none_or(|parts| parts == 0), "{kept:?}");
}

#[test]
fn a_json_part_that_breaks_its_contract_is_never_kept() {
    let (unit, dir) = rig();
    let text = "id = \"sprite\"\nname = \"Sprite\"\n[[parts]]\nname = \"frame\"\n\
                accepts = [\"application/json\"]\ncontract = \"data@1\"\n\
                spec = { schema = { type = \"object\", required = [\"beats\"] } }\n";
    unit.rig
        .store
        .inner
        .save_kind(&toml::from_str(text).unwrap())
        .unwrap();
    unit.rig.backend.inner.on_run_file(Ok(b"{}".to_vec()));
    let mut wrote = plan(&[("sprite", None)], None);
    wrote.makes = vec!["application/json".to_owned()];
    let notes = keep(
        &unit,
        &record(wrote),
        vec![output("beats", "b.json", "application/json")],
    );
    assert!(
        notes
            .iter()
            .any(|note| note.contains("breaks its contract data@1")),
        "{notes:?}"
    );
    let kept = saved(&dir, "sprite/beats").map(|item| item.parts.len());
    assert!(kept.is_none_or(|parts| parts == 0), "{kept:?}");
}

/// The story rig with the hop game's kinds and items, in the project and
/// in the task's copy of it.
fn hop_rig() -> (Unit, PathBuf) {
    use crate::tests::wrong_files::{hop_items, hop_kinds};
    let (unit, dir) = rig();
    let copy = FsStateStore::new(&dir);
    for kind in hop_kinds() {
        unit.rig.store.inner.save_kind(&kind).unwrap();
    }
    for item in hop_items() {
        unit.rig.store.inner.save_item(&item).unwrap();
        copy.save_item(&item).unwrap();
    }
    (unit, dir)
}

#[test]
fn the_same_wrong_file_is_refused_by_landing_with_the_one_check_s_error() {
    // Live run 15's hop sprite landed with 4 of its 6 frames: landing held
    // the index to its file schema alone. Every part is held to the one
    // check now, and a file that breaks it is never kept. The one file
    // landing can mend is a picture: a 48x48 for a 32x32 slot is cut out
    // and scaled to its rules first, and what is kept holds to them.
    for wrong in crate::tests::wrong_files::wrong_files() {
        let (unit, dir) = hop_rig();
        unit.rig.backend.inner.on_run_file(Ok(wrong.bytes.clone()));
        let target = key(wrong.item);
        let mut plan = plan(&[(target.kind.as_str(), None)], Some(wrong.item));
        plan.slot = Some(wrong.slot.to_owned());
        plan.makes = vec![wrong.mime.to_owned()];
        let made = vec![output(wrong.name, wrong.name, wrong.mime)];
        let notes = keep(&unit, &record(plan), made);
        let item = saved(&dir, wrong.item).unwrap();
        let kept = item.parts.iter().find(|part| part.slot == wrong.slot);
        if wrong.mime.starts_with("image/") {
            assert_eq!(notes, Vec::<String>::new(), "{}", wrong.name);
            let bytes = std::fs::read(dir.join(kept.unwrap().path.as_str())).unwrap();
            let picture = image::load_from_memory(&bytes).unwrap();
            assert_eq!((picture.width(), picture.height()), (32, 32));
            continue;
        }
        let said = wrong.error.to_string();
        assert!(
            notes.iter().any(|note| note.contains(&said)),
            "{}: {notes:?}",
            wrong.name
        );
        assert!(kept.is_none(), "{} was kept: {:?}", wrong.name, item.parts);
    }
}

/// Write a joined file of `bytes` for `key`'s `name` in the copy at `dir`.
fn joined_file(dir: &Path, key: &str, name: &str, bytes: &[u8]) {
    let folder = dir.join(crate::context_mcp::JOINED).join(key);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(name), bytes).unwrap();
}

#[test]
fn a_part_its_run_joined_from_segments_lands_on_its_item_from_the_copy() {
    let (unit, dir) = hop_rig();
    let joined = crate::context_mcp::JOINED;
    let bytes = crate::tests::wrong_files::wav(60.0);
    joined_file(&dir, "level/one", "music.wav", &bytes);
    // A second item's join in the same run lands on that item, not this
    // task's target; a part its kind lacks is said and kept nowhere.
    joined_file(&dir, "level/two", "music.wav", &bytes);
    joined_file(&dir, "level/one", "nothing.wav", &bytes);
    let mut plan = plan(&[("level", Some("music"))], Some("level/one"));
    plan.slot = Some("music".to_owned());
    plan.makes = vec!["audio/*".to_owned()];
    let mut result = result(Vec::new());
    let kept =
        unit.service
            .keep_outputs(&record(plan.clone()), &TaskStatus::Succeeded, &mut result);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    assert!(
        kept.lines
            .contains(&"Kept as level/one: its music, joined from segments.".to_owned()),
        "{:?}",
        kept.lines
    );
    let wasnt: Vec<&String> = result
        .notes
        .iter()
        .filter(|note| note.contains("wasn't kept"))
        .collect();
    assert_eq!(wasnt.len(), 1, "{:?}", result.notes);
    assert!(wasnt[0].starts_with("level/one's joined nothing wasn't kept: level has no part"));
    for id in ["level/one", "level/two"] {
        let item = saved(&dir, id).unwrap();
        let music = item.parts.iter().find(|part| part.slot == "music").unwrap();
        assert!(!music.path.as_str().starts_with(joined), "{}", music.path);
        assert_eq!(std::fs::read(dir.join(music.path.as_str())).unwrap(), bytes);
    }
    assert!(!dir.join(joined).exists(), "the joined folder never lands");
    // Read from the copy, never fetched from the run.
    let fetched = unit.rig.backend.calls().into_iter().any(|call| {
        matches!(
            call,
            polywright_backend::fake::FakeBackendCall::RunFile { .. }
        )
    });
    assert!(!fetched);
    // Joined again, the part is replaced, never kept twice.
    joined_file(&dir, "level/one", "music.wav", &bytes);
    let mut again = TaskResult::default();
    unit.service
        .keep_outputs(&record(plan.clone()), &TaskStatus::Succeeded, &mut again);
    let item = saved(&dir, "level/one").unwrap();
    let held = item
        .parts
        .iter()
        .filter(|part| part.slot == "music")
        .count();
    assert_eq!(held, 1);
    // A task that failed leaves no joined folder either.
    joined_file(&dir, "level/one", "music.wav", &bytes);
    let failed = TaskStatus::Failed {
        message: "no".to_string(),
    };
    let mut said = TaskResult::default();
    unit.service
        .keep_outputs(&record(plan.clone()), &failed, &mut said);
    assert!(!dir.join(joined).exists());
    // Nor does one whose kinds can't be read.
    joined_file(&dir, "level/one", "music.wav", &bytes);
    unit.rig.store.fail.set("load_kinds");
    let mut said = TaskResult::default();
    unit.service
        .keep_outputs(&record(plan), &TaskStatus::Succeeded, &mut said);
    assert!(!said.notes.is_empty());
    assert!(!dir.join(joined).exists());
}

mod alike;
mod handed;
mod made;

#[test]
fn a_record_lands_without_the_fields_its_kind_does_not_name() {
    let (unit, _) = rig();
    let (catalog, _) = unit.service.kinds().unwrap();
    // A shot has a `title`. The record came back with a field it lacks, and
    // one it held that the kind lacks, changed.
    let mut was = ItemRecord::new(kind("shot"), ItemId("x".to_string()));
    was.fields.insert("title".into(), "Old".into());
    was.fields.insert("area".into(), "pond".into());
    let mut item = was.clone();
    item.fields.insert("title".into(), "New".into());
    item.fields.insert("area".into(), "lake".into());
    item.fields.insert("subtitle".into(), "x".into());
    let said = without_strays(&mut item, &Ok(Some(was)), &catalog, &key("shot/x"));
    assert_eq!(item.fields["title"], "New");
    assert_eq!(item.fields["area"], "pond");
    assert!(!item.fields.contains_key("subtitle"));
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].starts_with(
            "shot/x was recorded without its field \"area\": it is not a field of a shot"
        ),
        "{said:?}"
    );
    assert!(said[1].contains("its fields are title"), "{said:?}");
    // A new item has nothing held: its stray goes.
    let mut fresh = ItemRecord::new(kind("shot"), ItemId("y".to_string()));
    fresh.fields.insert("area".into(), "lake".into());
    let said = without_strays(&mut fresh, &Ok(None), &catalog, &key("shot/y"));
    assert!(fresh.fields.is_empty());
    assert_eq!(said.len(), 1);
    // An item that could not be read is not judged at all.
    let mut unread = ItemRecord::new(kind("shot"), ItemId("z".to_string()));
    unread.fields.insert("area".into(), "lake".into());
    let said = without_strays(&mut unread, &Err("gone".into()), &catalog, &key("shot/z"));
    assert!(said.is_empty());
    assert_eq!(unread.fields["area"], "lake");
}
