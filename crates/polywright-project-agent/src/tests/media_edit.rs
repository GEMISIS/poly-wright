//! The media editor end to end: the Project Agent dispatches it with a
//! file, it runs on a model that takes and gives the file's type, and its
//! change lands over the file, kept in History so it can be undone; or no
//! model set up can, nothing runs, and the user is offered a provider.

use std::io::Cursor;

use polywright_agents::MEDIA_EDITOR_ID;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::capability::ModelInfo;
use polywright_core::conversation::MessageContent;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore as _;
use polywright_core::task::{RunOutput, TaskDisposition, TaskStatus};
use polywright_core::{Command, Event, TaskId};
use serde_json::json;

use super::kinds::muse;
use super::media_lands::{ended, finish};
use super::support::*;

/// A model that takes a picture in and gives one out, known to edit.
pub(crate) fn gpt_image() -> ModelInfo {
    ModelInfo {
        provider: "openai".to_string(),
        model: "gpt-image-1".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: vec!["image/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// A speech chat model: it takes and gives sound, but never edits it.
pub(crate) fn gpt_audio() -> ModelInfo {
    ModelInfo {
        provider: "openai".to_string(),
        model: "gpt-audio-mini".to_string(),
        input_types: vec!["text/*".to_string(), "audio/*".to_string()],
        output_types: vec!["text/*".to_string(), "audio/*".to_string()],
        ..gpt_image()
    }
}

/// A PNG of `width` x `height`, every pixel `color`.
pub(crate) fn picture(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba(color));
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A rig whose Project Agent dispatches the media editor on `file` with
/// `task`, autonomously, knowing the shipped editor, Leviath listing
/// `models`, and the project holding `bytes` at `file`.
fn editing(file: &str, bytes: &[u8], models: Vec<ModelInfo>) -> Harness {
    let args = json!({
        "specialist": MEDIA_EDITOR_ID,
        "title": "Make the sky orange",
        "task": "Make the sky orange.",
        "file": file,
    });
    let dispatch = calls(vec![call("d", DISPATCH_SPECIALIST, args)]);
    asking(dispatch, (file, bytes), models, None)
}

/// A rig whose Project Agent makes the call `first`, autonomously,
/// knowing the shipped editor, Leviath listing `models`, the project
/// holding `bytes` at `file`, and the store holding `earlier`.
fn asking(
    first: Step,
    (file, bytes): (&str, &[u8]),
    models: Vec<ModelInfo>,
    earlier: Option<polywright_core::task::TaskRecord>,
) -> Harness {
    let mut rig = Rig::new(vec![first, reply("On it.")])
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        })
        .with_lander();
    let shipped = polywright_agents::catalog()
        .specialist(MEDIA_EDITOR_ID)
        .cloned();
    rig.catalog.specialists.extend(shipped);
    rig.backend.inner.on_models(Ok(models));
    let at = rig.project.root.join(file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, bytes).unwrap();
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    if let Some(record) = earlier {
        rig.store.inner.save_task(&record).unwrap();
    }
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the sky orange");
    h
}

/// What the editor's model made: a part its stage holds.
fn made(mime: &str) -> RunOutput {
    RunOutput {
        name: "image".to_string(),
        path: "image".to_string(),
        mime: mime.to_string(),
        sha256: Some("5ca1ab1e".to_string()),
        size: None,
        part: true,
    }
}

/// Wait until `task` has landed, or was undone (`undone`).
fn settled(h: &mut Harness, task: &TaskId, undone: bool) {
    let want = match undone {
        true => TaskDisposition::Undone,
        false => TaskDisposition::Landed,
    };
    let task = task.clone();
    h.until("the task settles", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.id == task && record.disposition == want)
        })
    });
}

#[test]
fn a_loose_picture_is_changed_in_place_at_its_own_size_and_undo_puts_it_back() {
    let before = picture(4, 2, [0, 0, 255, 255]);
    let mut h = editing("art/cover.png", &before, vec![muse(), gpt_image()]);
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    // It runs on the model that edits pictures, bare, given the file alone.
    let stage = &request.graph["stages"][0];
    assert_eq!(stage["model"]["models"], json!([{"model": "gpt-image-1"}]));
    assert_eq!(request.specialist, MEDIA_EDITOR_ID);
    assert_eq!(request.attachments.len(), 1);
    assert_eq!(request.attachments[0].mime, "image/png");
    assert_eq!(
        request.attachments[0].region.as_deref(),
        Some("attachments")
    );
    let landing = h.rig.store.inner.load_tasks().unwrap();
    let edit = landing[0].landing.as_ref().unwrap().edit.clone().unwrap();
    assert_eq!(
        (edit.path.as_str(), edit.mime.as_str()),
        ("art/cover.png", "image/png")
    );
    // The model answers twice the size, the same shape, in orange.
    let after = picture(8, 4, [255, 128, 0, 255]);
    h.rig.backend.inner.on_run_file(Ok(after));
    finish(&h, &task, "Made the sky orange.", vec![made("image/png")]);
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded, "{record:?}");
    let summary = record.result.unwrap().summary;
    assert!(
        summary.contains("Changed art/cover.png in place."),
        "{summary}"
    );
    assert!(summary.contains("scaled back to 4x2"), "{summary}");
    settled(&mut h, &task, false);
    let root = h.rig.project.root.clone();
    let landed = image::load_from_memory(&std::fs::read(root.join("art/cover.png")).unwrap())
        .unwrap()
        .to_rgba8();
    assert_eq!(landed.dimensions(), (4, 2));
    assert_eq!(landed.get_pixel(1, 1).0, [255, 128, 0, 255]);
    // History puts the old bytes back.
    h.send(Command::UndoTask(task.clone()));
    settled(&mut h, &task, true);
    assert_eq!(std::fs::read(root.join("art/cover.png")).unwrap(), before);
    h.stop();
}

#[test]
fn a_sound_no_model_edits_runs_nothing_and_offers_a_provider() {
    // The speech chat model takes and gives sound, but is not made to edit
    // it: nothing runs, and the request for a model is raised.
    let wav = super::wrong_files::wav(1.0);
    let mut h = editing("sounds/theme.wav", &wav, vec![muse(), gpt_audio()]);
    let requests = h.requests(2);
    let (said, failed) = result_of(&requests[1], "d");
    assert!(!failed, "{said}");
    assert!(said.starts_with("Nothing ran: no model the user has set up can change audio/wav files in place, so sounds/theme.wav is as it was."), "{said}");
    let raised = h.next("the request for a model", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    });
    let Event::CapabilityNeeded {
        for_what, needs, ..
    } = raised
    else {
        unreachable!()
    };
    assert_eq!(for_what, "Media editor");
    assert_eq!(needs[1].purpose.as_deref(), Some("audio_edit"));
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_dispatch_without_a_file_or_outside_the_project_is_refused() {
    for (file, words) in [
        (json!(null), "name it in `file`"),
        (json!("../elsewhere.png"), "contains \"..\""),
    ] {
        let mut args = json!({
            "specialist": MEDIA_EDITOR_ID,
            "title": "Draw a cat",
            "task": "Draw a cat.",
        });
        if !file.is_null() {
            args["file"] = file;
        }
        let mut rig = Rig::new(vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
            reply("Sorry."),
        ]);
        let shipped = polywright_agents::catalog()
            .specialist(MEDIA_EDITOR_ID)
            .cloned();
        rig.catalog.specialists.extend(shipped);
        let mut h = rig.start();
        let conversation = h.open();
        h.say(&conversation, "Draw a cat");
        let requests = h.requests(2);
        let (said, failed) = result_of(&requests[1], "d");
        assert!(failed, "{said}");
        assert!(said.contains(words), "{said}");
        assert!(h.rig.backend.started().is_empty());
        h.stop();
    }
}

#[test]
fn under_guide_me_and_balanced_the_editor_asks_before_it_runs() {
    for autonomy in [AutonomyLevel::GuideMe, AutonomyLevel::Balanced] {
        let args = json!({
            "specialist": MEDIA_EDITOR_ID,
            "title": "Make the sky orange",
            "task": "Make the sky orange.",
            "file": "art/cover.png",
        });
        let mut rig = Rig::new(vec![calls(vec![call("d", DISPATCH_SPECIALIST, args)])]).settings(
            UserSettings {
                autonomy,
                ..UserSettings::default()
            },
        );
        let shipped = polywright_agents::catalog()
            .specialist(MEDIA_EDITOR_ID)
            .cloned();
        rig.catalog.specialists.extend(shipped);
        rig.backend.inner.on_models(Ok(vec![muse(), gpt_image()]));
        let at = rig.project.root.join("art/cover.png");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, picture(2, 2, [0, 0, 0, 255])).unwrap();
        let mut h = rig.start();
        let conversation = h.open();
        h.say(&conversation, "Make the sky orange");
        let question = h.question();
        assert!(
            question.prompt.contains("media-editor"),
            "{}",
            question.prompt
        );
        assert!(h.rig.backend.started().is_empty());
        h.stop();
    }
}

#[test]
fn a_model_nothing_is_known_of_runs_the_edit_only_alone_and_the_agent_is_told() {
    let painter = ModelInfo {
        provider: "acme".to_string(),
        model: "acme-paint-1".to_string(),
        ..gpt_image()
    };
    let cover = picture(2, 2, [0, 0, 0, 255]);
    let mut h = editing("art/cover.png", &cover, vec![muse(), painter]);
    let _ = h.task_started();
    let requests = h.requests(2);
    let (said, failed) = result_of(&requests[1], "d");
    assert!(!failed, "{said}");
    assert!(
        said.ends_with(
            "PolyWright can't confirm acme-paint-1 is made for editing image files; it is the \
             only model set up that might do it."
        ),
        "{said}"
    );
    h.stop();
}

#[test]
fn a_follow_up_on_an_edit_changes_the_same_file_again() {
    let mut earlier = super::records::task(9, TaskStatus::Succeeded, &[]);
    earlier.specialist = MEDIA_EDITOR_ID.to_string();
    earlier.landing = Some(polywright_core::task::TaskLanding {
        edit: Some(polywright_core::task::FileEdit {
            path: "art/cover.png".to_string(),
            mime: "image/png".to_string(),
            handed: None,
        }),
        ..polywright_core::task::TaskLanding::default()
    });
    let args = json!({"from": "task_9", "title": "Warmer", "task": "Warmer still."});
    let follow = calls(vec![call(
        "d",
        polywright_backend::tools::FOLLOW_UP_TASK,
        args,
    )]);
    let cover = picture(2, 2, [0, 0, 0, 255]);
    let mut h = asking(
        follow,
        ("art/cover.png", &cover),
        vec![muse(), gpt_image()],
        Some(earlier),
    );
    let task = h.task_started();
    let started = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(started.specialist, MEDIA_EDITOR_ID);
    let records = h.rig.store.inner.load_tasks().unwrap();
    let record = records.iter().find(|record| record.id == task).unwrap();
    let edit = record.landing.as_ref().unwrap().edit.as_ref().unwrap();
    assert_eq!(edit.path, "art/cover.png");
    // Its model reads the new ask alone: the file as it is now is what
    // came before, never the earlier task's report.
    assert_eq!(started.instructions, "Warmer still.");
    assert_eq!(
        record.runs_as.as_deref(),
        Some("inline: its graph and models are made for the file it changes")
    );
    h.stop();
}

#[test]
fn only_the_edited_file_lands_whatever_else_the_run_left_in_its_copy() {
    let before = picture(4, 2, [0, 0, 255, 255]);
    let mut h = editing("art/cover.png", &before, vec![muse(), gpt_image()]);
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    // What a model writes beside the file it was given, and a file of its
    // own, in the task's copy of the project.
    let copy = request.workdir.clone();
    std::fs::write(copy.join("art/cover-5ca1ab1e.png"), b"beside").unwrap();
    std::fs::write(copy.join("image.png"), b"made").unwrap();
    std::fs::write(copy.join("index.html"), b"changed").unwrap();
    h.rig
        .backend
        .inner
        .on_run_file(Ok(picture(4, 2, [255, 128, 0, 255])));
    finish(&h, &task, "Done.", vec![made("image/png")]);
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded, "{record:?}");
    settled(&mut h, &task, false);
    let landed = h.rig.store.inner.load_tasks().unwrap();
    let landed = landed.iter().find(|record| record.id == task).unwrap();
    assert_eq!(landed.landing.as_ref().unwrap().files, ["art/cover.png"]);
    let root = h.rig.project.root.clone();
    assert!(!root.join("art/cover-5ca1ab1e.png").exists());
    assert!(!root.join("image.png").exists());
    assert_ne!(std::fs::read(root.join("index.html")).unwrap(), b"changed");
    h.stop();
}

#[test]
fn a_panel_button_can_t_start_the_editor_and_none_is_offered_it() {
    let mut rig = Rig::new(Vec::new());
    let shipped = polywright_agents::catalog()
        .specialist(MEDIA_EDITOR_ID)
        .cloned();
    rig.catalog.specialists.extend(shipped);
    let unit = rig.unit();
    unit.service.open_conversation();
    assert!(
        !unit
            .service
            .button_agents()
            .contains(&MEDIA_EDITOR_ID.to_string())
    );
    let ask = polywright_core::worker::InvokeAsk {
        agent: MEDIA_EDITOR_ID.to_owned(),
        ..Default::default()
    };
    let refused = unit
        .service
        .invoke_once("board", "Board", &ask)
        .unwrap_err();
    assert_eq!(refused.said, crate::media_edit::NOT_ITS_GRAPH);
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn its_card_and_page_say_its_model_is_picked_for_each_file() {
    let mut rig = Rig::new(Vec::new());
    let shipped = polywright_agents::catalog()
        .specialist(MEDIA_EDITOR_ID)
        .cloned();
    rig.catalog.specialists.extend(shipped);
    let unit = rig.unit();
    let note = polywright_agents::media_editor::MODELS_NOTE;
    let cards = unit.service.agent_summaries();
    let card = cards
        .iter()
        .find(|card| card.id == MEDIA_EDITOR_ID)
        .unwrap();
    assert_eq!(card.models_note.as_deref(), Some(note));
    let coder = cards.iter().find(|card| card.id == "coder").unwrap();
    assert_eq!(coder.models_note, None);
    let page = unit.service.agent_page_now(MEDIA_EDITOR_ID).unwrap();
    assert_eq!(page.specialist.model_reason, note);
    let stage = &page.specialist.graph["stages"][0];
    assert_eq!(stage["model"]["models"], json!([]));
}

#[test]
fn an_edit_whose_copy_can_t_be_made_starts_nothing_and_says_why() {
    let args = json!({
        "specialist": MEDIA_EDITOR_ID,
        "title": "Make the sky orange",
        "task": "Make the sky orange.",
        "file": "art/cover.png",
    });
    let dispatch = calls(vec![call("d", DISPATCH_SPECIALIST, args)]);
    let cover = picture(2, 2, [0, 0, 0, 255]);
    let mut rig = Rig::new(vec![dispatch, reply("Sorry.")]).settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    let shipped = polywright_agents::catalog()
        .specialist(MEDIA_EDITOR_ID)
        .cloned();
    rig.catalog.specialists.extend(shipped);
    rig.backend.inner.on_models(Ok(vec![muse(), gpt_image()]));
    let at = rig.project.root.join("art/cover.png");
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, &cover).unwrap();
    rig.lander.fail("open");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the sky orange");
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(said.contains("private copy"), "{said}");
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn under_guide_me_the_editor_runs_once_the_user_says_so() {
    use polywright_core::conversation::Answer;
    let args = json!({
        "specialist": MEDIA_EDITOR_ID,
        "title": "Make the sky orange",
        "task": "Make the sky orange.",
        "file": "art/cover.png",
    });
    let mut rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("On it."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    })
    .with_lander();
    let shipped = polywright_agents::catalog()
        .specialist(MEDIA_EDITOR_ID)
        .cloned();
    rig.catalog.specialists.extend(shipped);
    rig.backend.inner.on_models(Ok(vec![muse(), gpt_image()]));
    let at = rig.project.root.join("art/cover.png");
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, picture(2, 2, [0, 0, 0, 255])).unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the sky orange");
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: Answer::Option(0),
    });
    let _ = h.task_started();
    let started = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(started.specialist, MEDIA_EDITOR_ID);
    assert_eq!(started.attachments[0].name, "cover.png");
    h.stop();
}

/// Live run 10: the editor's model answered a picture edit with words,
/// three times, and Leviath gave up on it.
#[test]
fn a_model_that_answers_without_the_picture_fails_in_plain_words_and_the_agent_is_told() {
    let cover = picture(2, 2, [0, 0, 0, 255]);
    let mut h = editing("art/cover.png", &cover, vec![muse(), gpt_image()]);
    h.rig.reasoner.push(reply("The edit didn't work."));
    // The run's record can't be read: the editor's one model is named.
    let down = polywright_backend::BackendError::Unavailable("down".to_string());
    h.rig.backend.inner.on_answered_models(Err(down));
    let task = h.task_started();
    let leviath = "the run failed: [no-media] stage 'edit' makes image, and 3 replies in a row \
        carried none. The last one held text: \"I cannot edit that picture.\" (27 characters). \
        A media model is not asked a fourth time: every reply is a paid generation. Check that \
        the stage's model makes image on the provider it ran on (`lev models show <model>`).";
    h.rig.backend.emit(
        &task,
        polywright_backend::TaskEvent::Accepted {
            task: task.clone(),
            run_id: "run_edit".to_string(),
        },
    );
    h.rig.backend.emit(
        &task,
        polywright_backend::TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Failed {
                message: leviath.to_string(),
            },
            result: None,
        },
    );
    let record = ended(&mut h, &task);
    let words = "gpt-image-1 answered 3 times in a row with words and no picture, so PolyWright \
        didn't ask it again: each answer is paid for. It said: \u{201c}I cannot edit that \
        picture.\u{201d}";
    assert_eq!(
        record.status,
        TaskStatus::Failed {
            message: words.to_string()
        }
    );
    // The card comes first, then the Project Agent's turn on the news.
    h.message(
        "the task's card",
        &|c| matches!(c, MessageContent::TaskFinished { task: ended, .. } if *ended == task),
    );
    let requests = h.requests(3);
    let told = format!("{:?}", requests[2].history);
    assert!(
        told.contains("[PolyWright] A task you started failed."),
        "{told}"
    );
    assert!(told.contains("Make the sky orange"), "{told}");
    assert!(told.contains(MEDIA_EDITOR_ID), "{told}");
    assert!(
        told.contains("--- the task's words ---\\ngpt-image-1 answered 3 times"),
        "{told}"
    );
    assert!(told.contains("Start nothing again yourself."), "{told}");
    h.message("the Project Agent's words", &|c| {
        *c == MessageContent::Text {
            text: "The edit didn't work.".to_string(),
        }
    });
    // The record was asked, and its failed read was taken as silence.
    let asked = h.rig.backend.inner.calls().into_iter().any(|call| {
        matches!(
            call,
            polywright_backend::fake::FakeBackendCall::AnsweredModels { .. }
        )
    });
    assert!(asked);
    h.stop();
}

/// A unit whose project holds a picture the Media editor changes with
/// gpt-image-1 alone, and an edit task of it whose run is `run`.
fn edited(run: &str) -> (Unit, polywright_core::task::TaskRecord) {
    let rig = Rig::new(Vec::new());
    rig.backend.inner.on_models(Ok(vec![muse(), gpt_image()]));
    let root = rig.project.root.clone();
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/cover.png"), picture(2, 2, [0, 0, 0, 255])).unwrap();
    std::fs::create_dir_all(root.join(".polywright")).unwrap();
    std::fs::write(root.join(".polywright/project.toml"), "").unwrap();
    let unit = rig.unit();
    let mut record = super::records::task(1, TaskStatus::Succeeded, &[]);
    record.specialist = MEDIA_EDITOR_ID.to_string();
    record.run_id = Some(run.to_string());
    record.landing = Some(polywright_core::task::TaskLanding {
        edit: Some(polywright_core::task::FileEdit {
            path: "art/cover.png".to_string(),
            mime: "image/png".to_string(),
            handed: None,
        }),
        ..Default::default()
    });
    (unit, record)
}

/// The model the editor's words name: the one the run's record says
/// answered, else its one listed model when the record is silent, and none
/// when the record names several.
#[test]
fn the_editor_s_model_is_named_from_the_run_s_record_first() {
    let answered = |models: &[&str]| -> polywright_backend::fake::AnsweredReply {
        Ok(Some(models.iter().map(|m| m.to_string()).collect()))
    };
    let (unit, record) = edited("run_named");
    unit.rig
        .backend
        .inner
        .on_answered_models(answered(&["openai/gpt-image-2"]));
    assert_eq!(
        unit.service.answered_by(&record, Some("edit")),
        Some("gpt-image-2".to_string())
    );
    let (unit, record) = edited("run_silent");
    assert_eq!(
        unit.service.answered_by(&record, Some("edit")),
        Some("gpt-image-1".to_string())
    );
    let (unit, record) = edited("run_several");
    unit.rig
        .backend
        .inner
        .on_answered_models(answered(&["gpt-image-1", "gpt-image-2"]));
    assert_eq!(unit.service.answered_by(&record, Some("edit")), None);
}
