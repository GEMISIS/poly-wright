//! The media editor's file, landed over itself.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use chrono::Utc;
use image::{GenericImageView as _, ImageFormat};
use polywright_backend::BackendError;
use polywright_context::testing::Seed;
use polywright_core::TaskId;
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
        created_at: Utc::now(),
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
    // Redrawn in the part's format, back at its size, on its own path.
    assert_eq!(looked(&dir, "art/mira.png"), ((2, 2), ORANGE));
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
