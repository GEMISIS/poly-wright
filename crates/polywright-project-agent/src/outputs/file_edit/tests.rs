//! The media editor's file, landed over itself.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::{GenericImageView as _, ImageFormat};
use polywright_backend::BackendError;
use polywright_context::testing::Seed;
use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::landing::Lander as _;
use polywright_core::store::{FsStateStore, ItemStore as _};
use polywright_core::task::{ItemPlan, TaskDisposition, TaskLanding};

use super::*;
use crate::tests::kinds::{key, with_story};
use crate::tests::media_edit::picture;
use crate::tests::support::*;

fn task() -> TaskId {
    TaskId("task_1".to_string())
}

/// A unit of the story project with the task's workspace open, its copy
/// of the project holding `bytes` at `path`, and its records.
fn rig(path: &str, bytes: &[u8]) -> (Unit, PathBuf) {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let workspace = rig.lander.open(&task()).unwrap();
    let at = workspace.dir.join(path);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, bytes).unwrap();
    let store = FsStateStore::new(&workspace.dir);
    std::fs::create_dir_all(store.dir()).unwrap();
    let mira = rig.store.inner.load_item(&key("character/mira"));
    store.save_item(&mira.unwrap().unwrap()).unwrap();
    rig.lander.set_changes(&task(), Vec::new());
    (rig.unit(), workspace.dir)
}

/// The editor's task on `path`, of the type `mime`, with `plan` when the
/// file is a part.
fn record(path: &str, mime: &str, plan: Option<ItemPlan>) -> TaskRecord {
    TaskRecord {
        id: task(),
        conversation: None,
        specialist: polywright_agents::MEDIA_EDITOR_ID.to_string(),
        title: "Recolor".to_string(),
        instructions: "Make it orange.".to_string(),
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
            items: plan,
            edit: Some(FileEdit {
                path: path.to_string(),
                mime: mime.to_string(),
                handed: None,
            }),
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

/// What the model made, of the type `mime`, held by the run.
fn made(mime: &str) -> RunOutput {
    RunOutput {
        name: "made".to_string(),
        path: "made".to_string(),
        mime: mime.to_string(),
        sha256: Some("5ca1ab1e".to_string()),
        size: None,
        part: true,
    }
}

/// The run's answer: `summary`, handing back `outputs`.
fn result(summary: &str, outputs: Vec<RunOutput>) -> TaskResult {
    TaskResult {
        summary: summary.to_string(),
        outputs,
        ..TaskResult::default()
    }
}

/// Land `record`'s edit, the run having ended `status` with `result`,
/// the backend answering `fetched`: what came of it, and the result after.
fn land(
    unit: &Unit,
    record: &TaskRecord,
    status: TaskStatus,
    (mut result, fetched): (TaskResult, Option<Vec<u8>>),
) -> (Result<Edited, String>, TaskResult) {
    if let Some(bytes) = fetched {
        unit.rig.backend.inner.on_run_file(Ok(bytes));
    }
    let landed = unit.service.land_edit(record, &status, &mut result);
    (landed, result)
}

/// Why `record`'s edit failed, on a copy of its own holding `before` at
/// `path`, its backend answering `fetched`.
fn refused(
    (path, before): (&str, &[u8]),
    record: &TaskRecord,
    (answer, fetched): (TaskResult, Option<Vec<u8>>),
) -> String {
    let (unit, _) = rig(path, before);
    let landed = land(&unit, record, TaskStatus::Succeeded, (answer, fetched));
    landed.0.unwrap_err()
}

/// `bytes`, a picture, encoded as `format`.
pub(super) fn as_format(bytes: &[u8], format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::load_from_memory(bytes)
        .unwrap()
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

/// The picture at `path` under `dir`: its size and its first pixel.
fn looked(dir: &Path, path: &str) -> ((u32, u32), [u8; 4]) {
    let picture = image::load_from_memory(&std::fs::read(dir.join(path)).unwrap()).unwrap();
    (picture.dimensions(), picture.to_rgba8().get_pixel(0, 0).0)
}

const BLUE: [u8; 4] = [0, 0, 255, 255];
const ORANGE: [u8; 4] = [255, 128, 0, 255];

#[test]
fn a_loose_picture_of_the_same_size_and_format_is_written_over_as_made() {
    let (unit, dir) = rig("art/cover.png", &picture(4, 2, BLUE));
    let after = picture(4, 2, ORANGE);
    let record = record("art/cover.png", "image/png", None);
    let answer = result("", vec![made("text/plain"), made("image/png")]);
    let fetched = (answer, Some(after.clone()));
    let (landed, result) = land(&unit, &record, TaskStatus::Succeeded, fetched);
    assert_eq!(landed, Ok(None));
    assert_eq!(std::fs::read(dir.join("art/cover.png")).unwrap(), after);
    assert_eq!(result.summary, "Changed art/cover.png in place.");
    assert!(unit.rig.backend.calls().contains(
        &polywright_backend::fake::FakeBackendCall::RunFile {
            run_id: "run_1".to_string(),
            file: RunFile::Blob("5ca1ab1e".to_string()),
        }
    ));
}

#[test]
fn a_picture_in_another_format_is_redrawn_and_one_of_the_same_shape_scaled_back() {
    let (unit, dir) = rig("art/cover.png", &picture(4, 2, BLUE));
    let webp = as_format(&picture(8, 4, ORANGE), ImageFormat::WebP);
    let record = record("art/cover.png", "image/png", None);
    let mut output = made("image/webp");
    output.part = false;
    let answer = result("Made it orange.", vec![output]);
    let (landed, result) = land(&unit, &record, TaskStatus::Succeeded, (answer, Some(webp)));
    assert_eq!(landed, Ok(None));
    assert_eq!(looked(&dir, "art/cover.png"), ((4, 2), ORANGE));
    assert_eq!(
        result.summary,
        "Made it orange.\n\nChanged art/cover.png in place. The model made it image/webp; it \
         was redrawn as image/png. The model made it 8x4; it was scaled back to 4x2."
    );
    assert!(unit.rig.backend.calls().contains(
        &polywright_backend::fake::FakeBackendCall::RunFile {
            run_id: "run_1".to_string(),
            file: RunFile::Artifact("made".to_string()),
        }
    ));
}

#[test]
fn a_sound_lands_in_its_own_format_however_that_is_spelled() {
    let wav = crate::tests::wrong_files::wav(1.0);
    let louder = crate::tests::wrong_files::wav(2.0);
    let record = record("sounds/theme.wav", "audio/wav", None);
    let (unit, dir) = rig("sounds/theme.wav", &wav);
    let answer = result("", vec![made("audio/x-wav")]);
    let fetched = (answer, Some(louder.clone()));
    assert_eq!(
        land(&unit, &record, TaskStatus::Succeeded, fetched).0,
        Ok(None)
    );
    assert_eq!(std::fs::read(dir.join("sounds/theme.wav")).unwrap(), louder);
    // An MP3 with no header to read, which the model calls `audio/mp3`, is
    // the MP3 the file is.
    let mp3 = self::record("sounds/theme.mp3", "audio/mpeg", None);
    let (unit, dir) = rig("sounds/theme.mp3", b"\xff\xfb old frames");
    let answer = result("", vec![made("audio/mp3")]);
    let fetched = (answer, Some(b"\xff\xfb new frames".to_vec()));
    assert_eq!(
        land(&unit, &mp3, TaskStatus::Succeeded, fetched).0,
        Ok(None)
    );
    let written = std::fs::read(dir.join("sounds/theme.mp3")).unwrap();
    assert_eq!(written, b"\xff\xfb new frames");
    // Its name, when it has one, says its type before what the run said.
    let (unit, _) = rig("sounds/theme.wav", &wav);
    let mut named = made("audio/mpeg");
    named.name = "theme-new.wav".to_string();
    let fetched = (result("", vec![named]), Some(b"raw samples".to_vec()));
    assert_eq!(
        land(&unit, &record, TaskStatus::Succeeded, fetched).0,
        Ok(None)
    );
    // Bytes, name and word that say nothing are taken as the file's type.
    let (unit, dir) = rig("sounds/theme.wav", &wav);
    let fetched = (result("", vec![made("audio/")]), Some(b"raw".to_vec()));
    assert_eq!(
        land(&unit, &record, TaskStatus::Succeeded, fetched).0,
        Ok(None)
    );
    assert_eq!(std::fs::read(dir.join("sounds/theme.wav")).unwrap(), b"raw");
    // An MP3 can't be turned into a WAV: nothing is written.
    let id3 = b"ID3\x04\x00\x00\x00\x00\x00\x00 a loop".to_vec();
    let answer = (result("", vec![made("audio/mpeg")]), Some(id3));
    assert_eq!(
        refused(("sounds/theme.wav", &wav), &record, answer),
        "Nothing landed: the model answered with audio/mpeg, and sounds/theme.wav is audio/wav; \
         PolyWright can't turn one into the other, so sounds/theme.wav was not changed."
    );
}

#[test]
fn a_run_that_gives_nothing_of_the_file_s_medium_fails_in_words() {
    let record = record("art/cover.png", "image/png", None);
    let cover = picture(2, 2, BLUE);
    let file = ("art/cover.png", cover.as_slice());
    let one = || result("", vec![made("image/png")]);
    assert_eq!(
        refused(
            file,
            &record,
            (result("I can't.", vec![made("text/plain")]), None)
        ),
        "Nothing landed: the run handed back no image file, so art/cover.png was not changed."
    );
    let unchanged = "Nothing landed: the model handed art/cover.png back empty or unchanged.";
    assert_eq!(refused(file, &record, (one(), Some(Vec::new()))), unchanged);
    assert_eq!(
        refused(file, &record, (one(), Some(cover.clone()))),
        unchanged
    );
    let (unit, _) = rig("art/cover.png", &cover);
    let gone = Err(BackendError::NotFound("made".to_string()));
    unit.rig.backend.inner.on_run_file(gone);
    let fetched = land(&unit, &record, TaskStatus::Succeeded, (one(), None)).0;
    let fetched = fetched.unwrap_err();
    assert!(
        fetched.starts_with("Nothing landed: PolyWright couldn't fetch the changed art/cover.png:"),
        "{fetched}"
    );
    // The copy lost its file.
    let (unit, dir) = rig("art/cover.png", &cover);
    std::fs::remove_file(dir.join("art/cover.png")).unwrap();
    let lost = (one(), Some(picture(2, 2, ORANGE)));
    let lost = land(&unit, &record, TaskStatus::Succeeded, lost)
        .0
        .unwrap_err();
    assert!(
        lost.starts_with("Nothing landed: PolyWright couldn't read art/cover.png:"),
        "{lost}"
    );
    // A record whose type doesn't read.
    let odd = self::record("art/cover.png", "image/", None);
    let odd = refused(file, &odd, (one(), Some(picture(2, 2, ORANGE))));
    assert!(
        odd.starts_with("Nothing landed: art/cover.png's type doesn't read"),
        "{odd}"
    );
}

#[test]
fn only_the_editor_s_succeeded_task_lands_this_way() {
    let (unit, dir) = rig("art/cover.png", &picture(2, 2, BLUE));
    let mut record = record("art/cover.png", "image/png", None);
    let answer = || result("", vec![made("image/png")]);
    let failed = TaskStatus::Failed {
        message: "no".to_string(),
    };
    assert_eq!(land(&unit, &record, failed, (answer(), None)).0, Ok(None));
    // Its run was lost: nothing to fetch from.
    record.run_id = None;
    let lost = land(&unit, &record, TaskStatus::Succeeded, (answer(), None)).0;
    assert_eq!(
        lost,
        Err(
            "Nothing landed: PolyWright lost track of the task's run, so art/cover.png was not \
             changed."
                .to_string()
        )
    );
    // Any other task.
    record.landing.as_mut().unwrap().edit = None;
    assert_eq!(
        land(&unit, &record, TaskStatus::Succeeded, (answer(), None)).0,
        Ok(None)
    );
    record.landing = None;
    assert_eq!(
        land(&unit, &record, TaskStatus::Succeeded, (answer(), None)).0,
        Ok(None)
    );
    assert_eq!(looked(&dir, "art/cover.png").1, BLUE);
}

#[test]
fn a_change_that_can_t_be_written_says_so() {
    use std::os::unix::fs::PermissionsExt as _;
    let (unit, dir) = rig("art/cover.png", &picture(2, 2, BLUE));
    let record = record("art/cover.png", "image/png", None);
    let folder = dir.join("art");
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let answer = result("", vec![made("image/png")]);
    let fetched = (answer, Some(picture(2, 2, ORANGE)));
    let said = land(&unit, &record, TaskStatus::Succeeded, fetched).0;
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        said.unwrap_err()
            .starts_with("PolyWright couldn't write art/cover.png:")
    );
}

#[test]
fn only_the_edited_file_is_left_changed_in_the_copy() {
    // The run wrote what it made beside the file, and a file of its own,
    // and changed and removed others: all put back as the project has them.
    let (unit, dir) = rig("art/cover.png", &picture(2, 2, BLUE));
    let root = unit.rig.project.root.clone();
    std::fs::write(dir.join("art/cover-5ca1ab1e.png"), b"beside").unwrap();
    std::fs::write(dir.join("made.png"), b"made").unwrap();
    std::fs::write(dir.join("index.html"), b"changed").unwrap();
    std::fs::remove_file(dir.join("src/app.js")).ok();
    unit.rig.lander.set_changes(
        &task(),
        vec![
            FileChange::Added("art/cover-5ca1ab1e.png".to_string()),
            FileChange::Added("made.png".to_string()),
            FileChange::Modified("index.html".to_string()),
            FileChange::Deleted("src/app.js".to_string()),
            FileChange::Modified("art/cover.png".to_string()),
        ],
    );
    let record = record("art/cover.png", "image/png", None);
    let fetched = (
        result("", vec![made("image/png")]),
        Some(picture(2, 2, ORANGE)),
    );
    assert_eq!(
        land(&unit, &record, TaskStatus::Succeeded, fetched).0,
        Ok(None)
    );
    assert!(!dir.join("art/cover-5ca1ab1e.png").exists());
    assert!(!dir.join("made.png").exists());
    let project = |path: &str| std::fs::read(root.join(path)).unwrap();
    assert_eq!(
        std::fs::read(dir.join("index.html")).unwrap(),
        project("index.html")
    );
    assert_eq!(
        std::fs::read(dir.join("src/app.js")).unwrap(),
        project("src/app.js")
    );
    assert_eq!(looked(&dir, "art/cover.png").1, ORANGE);
}

/// The plan of the editor's task on Mira's sheet.
fn sheet_plan() -> ItemPlan {
    ItemPlan {
        repairing: None,
        agent: polywright_agents::MEDIA_EDITOR_ID.to_string(),
        produces: vec![polywright_core::kind::KindRef {
            kind: key("character/mira").kind,
            slot: Some("sheet".to_string()),
        }],
        from: Vec::new(),
        target: Some(key("character/mira")),
        slot: Some("sheet".to_string()),
        count: None,
        prompt: "Make it orange.".to_string(),
        animation: None,
        pieces: None,
        makes: vec!["image/*".to_string()],
        passed_over: None,
    }
}

#[test]
fn a_part_s_change_lands_as_its_part_on_its_own_path_at_its_size_with_its_record() {
    let (unit, dir) = rig("art/mira.png", &picture(2, 2, BLUE));
    let record = record("art/mira.png", "image/png", Some(sheet_plan()));
    // A model that answers four times the size, the same shape, in WebP.
    let webp = as_format(&picture(8, 8, ORANGE), ImageFormat::WebP);
    unit.rig.backend.inner.on_run_file(Ok(webp));
    let mut result = result("Done.", vec![made("image/webp")]);
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    // Redrawn in the part's format, back at its size, on its own path;
    // said to be changed once it is kept, before the item it was kept as.
    assert_eq!(looked(&dir, "art/mira.png"), ((2, 2), ORANGE));
    assert!(!result.summary.contains("Changed"), "{}", result.summary);
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert!(
        result
            .summary
            .starts_with("Done.\n\nChanged art/mira.png in place."),
        "{}",
        result.summary
    );
    assert!(
        result.summary.contains("scaled back to 2x2"),
        "{}",
        result.summary
    );
    let item = made_item(&dir, "character/mira");
    assert_eq!(item.parts.len(), 1);
    assert_eq!(item.parts[0].path.as_str(), "art/mira.png");
    assert_eq!(item.parts[0].blob.mime_type.as_str(), "image/png");
    assert_eq!(
        item.provenance.and_then(|made| made.agent).as_deref(),
        Some(polywright_agents::MEDIA_EDITOR_ID)
    );
    // Nothing of its medium: said, and nothing is kept.
    let mut empty = self::result("", Vec::new());
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut empty);
    assert_eq!(
        kept.missing.as_deref(),
        Some("Nothing landed: the run handed back no image file, so art/mira.png was not changed.")
    );
}

/// The item `text` as the task at `dir` made it.
fn made_item(dir: &Path, text: &str) -> polywright_core::item::ItemRecord {
    crate::tests::support::made(dir)
        .load_item(&key(text))
        .unwrap()
        .unwrap()
}

/// A unit with the hero kind's animated sprite, the task's workspace open,
/// and the knight in its copy: a key pose, an idle of two frames and a walk
/// of three, kept as one sheet beside its index. The knight, and the
/// sheet's path.
fn knight_rig() -> (Unit, PathBuf, polywright_core::item::ItemRecord, String) {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    for kind in crate::tests::animation::animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let workspace = rig.lander.open(&task()).unwrap();
    let (knight, sheet) = crate::tests::animation::knight_sheet(&workspace.dir, BLUE);
    let store = FsStateStore::new(&workspace.dir);
    std::fs::create_dir_all(store.dir()).unwrap();
    store.save_item(&knight).unwrap();
    rig.store.inner.save_item(&knight).unwrap();
    rig.lander.set_changes(&task(), Vec::new());
    (rig.unit(), workspace.dir, knight, sheet)
}

/// The plan of the editor's task on the knight's sprite.
fn sprite_plan() -> ItemPlan {
    ItemPlan {
        produces: vec![polywright_core::kind::KindRef {
            kind: key("hero/knight").kind,
            slot: Some("sprite".to_string()),
        }],
        target: Some(key("hero/knight")),
        slot: Some("sprite".to_string()),
        ..sheet_plan()
    }
}

/// The paths of `item`'s parts, in the order the item holds them.
fn paths(item: &polywright_core::item::ItemRecord) -> Vec<String> {
    item.parts
        .iter()
        .map(|part| part.path.to_string())
        .collect()
}

/// Land the editor's change of the knight's `path`, the model answering
/// `answer`: what was kept, and the notes.
fn edit_knight(unit: &Unit, path: &str, answer: Vec<u8>) -> (crate::outputs::Kept, Vec<String>) {
    let record = record(path, "image/png", Some(sprite_plan()));
    unit.rig.backend.inner.on_run_file(Ok(answer));
    let mut result = result("Done.", vec![made("image/png")]);
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    (kept, result.notes)
}

/// The knight's key pose: its picture that is neither its sheet nor its
/// index.
fn key_pose(knight: &polywright_core::item::ItemRecord, sheet: &str) -> String {
    let pose = knight
        .parts
        .iter()
        .find(|part| part.path.as_str() != sheet && part.blob.mime_type.kind() == "image");
    pose.unwrap().path.as_str().to_owned()
}

#[test]
fn an_animated_part_s_key_pose_changed_in_place_is_held_to_the_frame_s_size() {
    let (unit, dir, knight, sheet) = knight_rig();
    let pose = key_pose(&knight, &sheet);
    let sheet_before = std::fs::read(dir.join(&sheet)).unwrap();
    // At the frame's size, it lands, cut out as the frames its maker
    // draws are, in its place, the sheet untouched.
    let (kept, notes) = edit_knight(&unit, &pose, crate::tests::animation::drawn(4));
    assert_eq!(kept.missing, None, "{notes:?}");
    assert!(kept.checked.findings.is_empty(), "{notes:?}");
    let (size, corner) = looked(&dir, &pose);
    assert_eq!(size, (4, 4));
    assert_ne!(corner, [255, 255, 255, 255]);
    assert_ne!(corner, BLUE);
    assert_eq!(std::fs::read(dir.join(&sheet)).unwrap(), sheet_before);
    assert_eq!(paths(&made_item(&dir, "hero/knight")), paths(&knight));
    // Another shape is refused with the frame's size, never the sheet's.
    let (unit, _, knight, sheet) = knight_rig();
    let pose = key_pose(&knight, &sheet);
    let mut wide = image::RgbaImage::from_pixel(8, 4, image::Rgba([255, 255, 255, 255]));
    wide.put_pixel(4, 2, image::Rgba(ORANGE));
    let mut out = Cursor::new(Vec::new());
    wide.write_to(&mut out, ImageFormat::Png).unwrap();
    let (kept, notes) = edit_knight(&unit, &pose, out.into_inner());
    assert!(kept.missing.is_some(), "{notes:?}");
    let said = notes.join("\n");
    assert!(said.contains("one frame of 4x4 pixels"), "{said}");
    assert!(said.contains("8x4 pixels"), "{said}");
    assert!(!said.contains("a sheet of exactly"), "{said}");
    assert_eq!(kept.checked.findings.len(), 1);
    // Bytes no reader takes are no frame either.
    let (unit, _, knight, sheet) = knight_rig();
    let pose = key_pose(&knight, &sheet);
    let (kept, notes) = edit_knight(&unit, &pose, b"not a picture".to_vec());
    assert!(kept.missing.is_some(), "{notes:?}");
}

#[test]
fn a_plain_picture_part_changed_in_place_is_still_made_to_fit_its_rules() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let badge = "id = \"badge\"\nname = \"Badge\"\n[[parts]]\nname = \"icon\"\n\
                 accepts = [\"image/*\"]\ncontract = \"image@1\"\n\
                 spec = { width = 8, height = 8, alpha = true }\n";
    rig.store
        .inner
        .save_kind(&toml::from_str(badge).unwrap())
        .unwrap();
    let workspace = rig.lander.open(&task()).unwrap();
    let path = "art/star.png";
    std::fs::create_dir_all(workspace.dir.join("art")).unwrap();
    std::fs::write(workspace.dir.join(path), picture(8, 8, BLUE)).unwrap();
    let mut star = crate::tests::kinds::item("badge/star");
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let bytes = picture(8, 8, BLUE);
    let at = panel_spec::path::ProjectPath::new(path).unwrap();
    star.parts.push(polywright_core::item::PartRef::detect(
        "icon", at, bytes, &registry,
    ));
    let store = FsStateStore::new(&workspace.dir);
    std::fs::create_dir_all(store.dir()).unwrap();
    store.save_item(&star).unwrap();
    rig.store.inner.save_item(&star).unwrap();
    rig.lander.set_changes(&task(), Vec::new());
    let unit = rig.unit();
    let plan = ItemPlan {
        produces: vec![polywright_core::kind::KindRef {
            kind: key("badge/star").kind,
            slot: Some("icon".to_string()),
        }],
        target: Some(key("badge/star")),
        slot: Some("icon".to_string()),
        ..sheet_plan()
    };
    let record = record(path, "image/png", Some(plan));
    // The model answers on a white background: it is cut out of it.
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(crate::tests::animation::drawn(8)));
    let mut result = result("Done.", vec![made("image/png")]);
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    // Trimmed to what is drawn and scaled to the slot's size: the white
    // corner the model drew is gone.
    let (size, corner) = looked(&workspace.dir, path);
    assert_eq!(size, (8, 8));
    assert_ne!(corner, [255, 255, 255, 255]);
}

#[test]
fn an_animated_sheet_changed_in_place_keeps_its_size_and_its_frames() {
    let (unit, dir, knight, sheet) = knight_rig();
    let size = looked(&dir, &sheet).0;
    let index = polywright_core::kind::animation::files::index_part(&knight, "sprite")
        .cloned()
        .unwrap();
    let indexed = std::fs::read(dir.join(index.path.as_str())).unwrap();
    let record = record(&sheet, "image/png", Some(sprite_plan()));
    // The model answers the whole sheet, orange, at its size.
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(picture(size.0, size.1, ORANGE)));
    let mut result = result("Done.", vec![made("image/png")]);
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    assert!(kept.checked.findings.is_empty(), "{:?}", result.notes);
    // The one picture it is, at its own size, every frame where it was:
    // never cut out or scaled to one frame's rules (a flat picture would
    // leave nothing once cut out).
    assert_eq!(looked(&dir, &sheet), (size, ORANGE));
    // The item's record of its frames is as it was, each file in its
    // place.
    let item = made_item(&dir, "hero/knight");
    assert!(item.parts.contains(&index), "{:?}", item.parts);
    let now = std::fs::read(dir.join(index.path.as_str())).unwrap();
    assert_eq!(now, indexed);
    assert_eq!(paths(&item), paths(&knight));
    // Kept, it is said to be changed, and nothing is said of a size.
    assert!(!result.notes.iter().any(|note| note.contains("came back")));
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert!(
        result
            .summary
            .contains(&format!("Changed {sheet} in place.")),
        "{}",
        result.summary
    );
}

#[test]
fn an_animated_sheet_changed_to_another_shape_is_refused_by_its_spec() {
    let (unit, dir, _, sheet) = knight_rig();
    let size = looked(&dir, &sheet).0;
    let record = record(&sheet, "image/png", Some(sprite_plan()));
    // The model answers another shape: it is not scaled to fit.
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(picture(size.0 * 2, size.1, ORANGE)));
    let mut result = result("Done.", vec![made("image/png")]);
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    assert!(kept.missing.is_some(), "{:?}", result.notes);
    let said = result.notes.join("\n");
    assert!(said.contains("breaks its contract"), "{said}");
    assert_eq!(kept.checked.findings.len(), 1);
    // Live run 10: the task that landed nothing said it was changed in
    // place and kept as made. It says only what came back, beside why it
    // was refused.
    let came = format!(
        "The change came back {}x{}, and {sheet} is {}x{}.",
        size.0 * 2,
        size.1,
        size.0,
        size.1
    );
    assert!(result.notes.contains(&came), "{:?}", result.notes);
    assert_eq!(result.summary, "Done.");
    assert!(
        kept.lines.iter().all(|line| !line.contains("in place")),
        "{:?}",
        kept.lines
    );
    assert!(!said.contains("kept as made"), "{said}");
}

#[test]
fn a_change_whose_item_is_not_recorded_is_never_said_to_be_changed() {
    // The badge kind asks every item for a rank the star has none of: its
    // picture holds, but its record can't be kept.
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let badge = "id = \"badge\"\nname = \"Badge\"\n\
                 fields = { type = \"object\", properties = { rank = { type = \"integer\" } }, \
                 required = [\"rank\"] }\n[[parts]]\nname = \"icon\"\n\
                 accepts = [\"image/*\"]\ncontract = \"image@1\"\n\
                 spec = { width = 8, height = 8, alpha = true }\n";
    rig.store
        .inner
        .save_kind(&toml::from_str(badge).unwrap())
        .unwrap();
    let workspace = rig.lander.open(&task()).unwrap();
    let path = "art/star.png";
    std::fs::create_dir_all(workspace.dir.join("art")).unwrap();
    std::fs::write(workspace.dir.join(path), picture(8, 8, BLUE)).unwrap();
    let mut star = crate::tests::kinds::item("badge/star");
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let at = panel_spec::path::ProjectPath::new(path).unwrap();
    star.parts.push(polywright_core::item::PartRef::detect(
        "icon",
        at,
        picture(8, 8, BLUE),
        &registry,
    ));
    let store = FsStateStore::new(&workspace.dir);
    std::fs::create_dir_all(store.dir()).unwrap();
    store.save_item(&star).unwrap();
    rig.lander.set_changes(&task(), Vec::new());
    let unit = rig.unit();
    let plan = ItemPlan {
        produces: vec![polywright_core::kind::KindRef {
            kind: key("badge/star").kind,
            slot: Some("icon".to_string()),
        }],
        target: Some(key("badge/star")),
        slot: Some("icon".to_string()),
        ..sheet_plan()
    };
    let record = record(path, "image/png", Some(plan));
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(crate::tests::animation::drawn(8)));
    let mut result = result("Done.", vec![made("image/png")]);
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    let notes = result.notes.join("\n");
    assert!(
        notes.contains("badge/star wasn't recorded as an item"),
        "{notes}"
    );
    assert!(
        kept.lines.iter().all(|line| !line.contains("in place")),
        "{:?}",
        kept.lines
    );
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert!(!result.summary.contains("Changed"), "{}", result.summary);
}

#[test]
fn a_change_made_from_the_enlarged_copy_lands_at_the_part_s_size_and_the_copy_back_is_no_change() {
    // Issue #356: the model is handed the 4x4 key pose enlarged 256
    // times, and answers at that size: it lands at the frame's size.
    let (unit, dir, knight, sheet) = knight_rig();
    let pose = key_pose(&knight, &sheet);
    let before = std::fs::read(dir.join(&pose)).unwrap();
    let handed = crate::outputs::enlarged(&before, &MimeType::parse("image/png").unwrap());
    let (by, copy) = handed.unwrap();
    assert_eq!(by, 256);
    let (kept, notes) = edit_knight(&unit, &pose, crate::tests::animation::drawn(1024));
    assert_eq!(kept.missing, None, "{notes:?}");
    assert_eq!(looked(&dir, &pose).0, (4, 4));
    // The copy handed back as it was is the file unchanged: nothing lands.
    let (unit, dir, knight, sheet) = knight_rig();
    let pose = key_pose(&knight, &sheet);
    let mut record = record(&pose, "image/png", Some(sprite_plan()));
    let edit = record
        .landing
        .as_mut()
        .and_then(|landing| landing.edit.as_mut());
    edit.unwrap().handed = Some(sha256_hex(&copy));
    let answer = result("Done.", vec![made("image/png")]);
    let (landed, _) = land(&unit, &record, TaskStatus::Succeeded, (answer, Some(copy)));
    let why = landed.unwrap_err();
    assert!(why.ends_with("back empty or unchanged."), "{why}");
    assert_eq!(std::fs::read(dir.join(&pose)).unwrap(), before);
}
