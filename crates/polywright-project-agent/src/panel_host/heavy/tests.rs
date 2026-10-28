//! Heavy transforms as media reader tasks: what each asks and answers, the
//! runner's one answer, and a Refresh.

use std::sync::{Arc, Mutex};

use polywright_backend::TaskEvent;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_testkit::wait_until;
use serde_json::json;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

fn unit(models: bool) -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    if models {
        rig.backend.inner.on_models(Ok(vec![muse()]));
    }
    rig.unit()
}

/// A heavy step `transform` on Mira's sheet.
fn request(unit: &Unit, transform: &str) -> HeavyRequest {
    let mira =
        polywright_core::store::ItemStore::load_item(&unit.rig.store.inner, &key("character/mira"))
            .unwrap()
            .unwrap();
    HeavyRequest {
        transform: transform.to_owned(),
        inputs: vec![mira],
        config: Default::default(),
        slot: Some("sheet".to_owned()),
    }
}

/// End the media reader's task as `status`, answering `summary`.
fn finish(unit: &Unit, status: TaskStatus, summary: &str) {
    let task = unit.rig.backend.wait_started(1)[0].task.clone();
    unit.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: Some(TaskResult {
                summary: summary.to_owned(),
                ..TaskResult::default()
            }),
        },
    );
}

#[test]
fn each_heavy_transform_asks_its_question_and_reads_its_answer() {
    assert_eq!(ask("tf.ocr").unwrap().0, "image/*");
    assert_eq!(ask("tf.transcribe").unwrap().0, "audio/*");
    assert!(ask("tf.image_regions").unwrap().2["properties"]["rows"].is_object());
    assert!(ask("tf.thumbnail").is_none());
    let read = output("tf.ocr", " {\"text\": \"EXIT\"} ").unwrap();
    assert_eq!(read.items[0].fields["text"], "EXIT");
    let rows = output("tf.image_regions", "{\"rows\": []}").unwrap();
    assert_eq!(rows.items[0].fields["rows"], json!([]));
    assert!(
        output("tf.ocr", "{\"rows\": []}")
            .unwrap_err()
            .contains("isn't what tf.ocr makes")
    );
    assert!(output("tf.image_regions", "[]").is_err());
    assert!(
        output("tf.ocr", "words")
            .unwrap_err()
            .contains("isn't JSON")
    );
}

/// Start `job` as a heavy step: its answer, when it comes.
fn start(unit: &Unit, job: &HeavyRequest) -> std::sync::mpsc::Receiver<Result<Output, String>> {
    let (answer, answered) = std::sync::mpsc::channel();
    let done: Completion = Box::new(move |outcome| answer.send(outcome).unwrap());
    unit.service.start_heavy(job, done);
    answered
}

#[test]
fn a_heavy_step_runs_as_a_media_reader_task_on_a_model_that_reads_it() {
    let unit = unit(true);
    let answered = start(&unit, &request(&unit, "tf.ocr"));
    // Nothing waits on a thread while the task goes: its end answers.
    assert!(answered.try_recv().is_err());
    assert!(format!("{:?}", unit.service.panels.heavy).contains("task_"));
    finish(&unit, TaskStatus::Succeeded, "{\"text\": \"EXIT\"}");
    let output = answered.recv().unwrap().unwrap();
    assert_eq!(output.items[0].fields["text"], "EXIT");
    let started = unit.rig.backend.started().remove(0);
    assert_eq!(started.specialist, polywright_agents::MEDIA_READER_ID);
    assert_eq!(
        started.graph["stages"][0]["model"]["models"][0]["model"],
        "muse-spark-1.3"
    );
    assert_eq!(started.attachments.len(), 1, "the sheet");
    assert!(started.instructions.starts_with("Read all the text"));
    // Answered once: a task's end heard again finds no one waiting.
    let record = unit.service.task_record(&started.task).unwrap();
    unit.service.heavy_ended(&record);
}

#[test]
fn a_task_that_fails_or_a_model_that_cant_read_it_is_the_steps_failure() {
    let unit = unit(true);
    let answered = start(&unit, &request(&unit, "tf.image_regions"));
    finish(&unit, TaskStatus::Cancelled, "");
    assert!(
        answered
            .recv()
            .unwrap()
            .unwrap_err()
            .contains("ended without an answer")
    );
    // With no model set up, nothing reads audio.
    let bare = self::unit(false);
    let audio = request(&bare, "tf.transcribe");
    let said = start(&bare, &audio).recv().unwrap().unwrap_err();
    assert!(
        said.starts_with("No model you set up reads audio/*"),
        "{said}"
    );
    // Not heavy, or nothing to read.
    assert!(
        unit.service
            .launch_heavy(&request(&unit, "tf.thumbnail"))
            .is_err()
    );
    let empty = HeavyRequest {
        inputs: Vec::new(),
        ..request(&unit, "tf.ocr")
    };
    assert!(
        unit.service
            .launch_heavy(&empty)
            .unwrap_err()
            .contains("no item to read")
    );
    // A catalog that can't be read.
    let unread = self::unit(false);
    unread
        .rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Unavailable(
            "down".to_owned(),
        )));
    assert!(
        unread
            .service
            .launch_heavy(&request(&unread, "tf.ocr"))
            .is_err()
    );
}

#[test]
fn a_task_that_cant_start_or_a_host_that_closes_ends_the_wait() {
    let unit = unit(true);
    unit.rig.lander.fail("open");
    assert!(
        unit.service
            .launch_heavy(&request(&unit, "tf.ocr"))
            .is_err()
    );
    let unit = self::unit(true);
    let answered = start(&unit, &request(&unit, "tf.ocr"));
    unit.rig.backend.wait_started(1);
    unit.service.stop_panels();
    assert_eq!(answered.recv().unwrap().unwrap_err(), CLOSED);
    // Started as the host stops, it ends at once.
    let late = start(&unit, &request(&unit, "tf.ocr"));
    assert_eq!(late.recv().unwrap().unwrap_err(), CLOSED);
}

#[test]
fn a_double_refresh_starts_one_task() {
    use panel_spec::binding::Binding;
    let unit = unit(true);
    unit.service.start_panels();
    let binding: Binding = serde_json::from_value(json!({
        "item": "character/mira",
        "transform": [{"tf": "tf.ocr"}]
    }))
    .unwrap();
    let request = SliceRequest {
        key: "text".to_owned(),
        binding,
        state: Default::default(),
    };
    // Pressed at once from many places, it starts once.
    let barrier = Arc::new(std::sync::Barrier::new(8));
    let presses: Vec<_> = (0..8)
        .map(|_| {
            let (service, barrier, request) = (
                Arc::clone(&unit.service),
                Arc::clone(&barrier),
                request.clone(),
            );
            std::thread::spawn(move || {
                barrier.wait();
                service.refresh_heavy("p", vec![request]);
            })
        })
        .collect();
    for press in presses {
        press.join().unwrap();
    }
    unit.rig.backend.wait_started(1);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(unit.rig.backend.started().len(), 1);
    finish(&unit, TaskStatus::Succeeded, "{\"text\": \"\"}");
}

#[test]
fn the_runner_answers_each_job_once_and_refuses_what_it_cant_run() {
    let unit = unit(true);
    let runner = LeviathRunner::new(Arc::downgrade(&unit.service));
    let answered: Arc<Mutex<Vec<Result<Output, String>>>> = Arc::default();
    let keep = Arc::clone(&answered);
    let done: Completion = Box::new(move |outcome| keep.lock().unwrap().push(outcome));
    assert_eq!(
        runner.start(request(&unit, "tf.ocr"), done).unwrap(),
        JobId(1)
    );
    finish(&unit, TaskStatus::Succeeded, "{\"text\": \"\"}");
    wait_until("the job's answer", &mut || {
        !answered.lock().unwrap().is_empty()
    });
    assert_eq!(answered.lock().unwrap().len(), 1);
    let never: Completion = Box::new(|_| panic!("refused jobs are not answered"));
    assert!(runner.start(request(&unit, "tf.thumbnail"), never).is_err());
    let gone = LeviathRunner::new(Weak::new());
    let never: Completion = Box::new(|_| panic!("refused jobs are not answered"));
    assert_eq!(
        gone.start(request(&unit, "tf.ocr"), never).unwrap_err(),
        "PolyWright is closing"
    );
}

#[test]
fn a_refresh_starts_the_heavy_steps_and_resolves_again() {
    use panel_spec::binding::Binding;
    let unit = unit(true);
    // Before the host starts, the transforms have no runner; once made,
    // they are kept.
    let early = unit.service.transforms() as *const Transforms;
    assert_eq!(early, unit.service.transforms() as *const Transforms);
    let unit = self::unit(true);
    unit.service.start_panels();
    let binding: Binding = serde_json::from_value(json!({
        "item": "character/mira",
        "transform": [{"tf": "tf.ocr"}]
    }))
    .unwrap();
    let request = SliceRequest {
        key: "text".to_owned(),
        binding,
        state: Default::default(),
    };
    unit.service.refresh_heavy("p", vec![request.clone()]);
    let started = unit.rig.backend.wait_started(1);
    assert_eq!(started[0].specialist, polywright_agents::MEDIA_READER_ID);
    // A binding that doesn't resolve is said, not started.
    let bad = SliceRequest {
        binding: serde_json::from_value(
            json!({"item": "character/ghost", "transform": [{"tf": "tf.nope"}]}),
        )
        .unwrap(),
        ..request
    };
    unit.service.refresh_heavy("p", vec![bad]);
    assert_eq!(unit.rig.backend.started().len(), 1);
    // Its task ends, so its job does.
    finish(&unit, TaskStatus::Succeeded, "{\"text\": \"\"}");
}
