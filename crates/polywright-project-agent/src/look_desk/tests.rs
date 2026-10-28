//! The look desk: a writer's look asks once, waits for its verdict, and
//! answers the same file the same way every time.

use std::time::Duration;

use polywright_testkit::{tracing_guard, wait_until};

use super::*;

fn request(hash: &str) -> LookRequest {
    LookRequest {
        hash: hash.to_string(),
        title: "Board".to_string(),
        description: "Every card.".to_string(),
        brief: "A board of every card.".to_string(),
    }
}

fn verdict(hash: &str, judged: Judged) -> LookVerdict {
    LookVerdict {
        hash: hash.to_string(),
        judged,
        problems: vec!["The badge fills the panel's height.".to_string()],
        polish: Vec::new(),
        summary: "The toolbar is stretched.".to_string(),
    }
}

const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(5);

#[test]
fn a_file_is_known_by_its_hash() {
    assert_eq!(panel_hash("{}"), panel_hash("{}"));
    assert_ne!(panel_hash("{}"), panel_hash("{ }"));
    assert_eq!(panel_hash("").len(), 64);
}

#[test]
fn no_wait_asks_for_no_look() {
    let work = tempfile::tempdir().unwrap();
    let looked = ask(work.path(), "board", &request("a"), Duration::ZERO, POLL);
    assert_eq!(looked, Looked::Skipped);
    assert!(!work.path().join(LOOK_DIR).exists());
}

#[test]
fn a_judged_file_gets_its_verdict_again_and_a_changed_one_no_second_look() {
    let work = tempfile::tempdir().unwrap();
    write_verdict(work.path(), "board", &verdict("a", Judged::Repair));
    let again = ask(work.path(), "board", &request("a"), WAIT, POLL);
    assert_eq!(again, Looked::Verdict(verdict("a", Judged::Repair)));
    let changed = ask(work.path(), "board", &request("b"), WAIT, POLL);
    assert_eq!(changed, Looked::Skipped);
    assert_eq!(requests(work.path()), Vec::new());
}

#[test]
fn a_check_waits_for_the_verdict_the_service_leaves() {
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().to_path_buf();
    let service = std::thread::spawn(move || {
        let mut asked = Vec::new();
        wait_until("a look is asked for", &mut || {
            asked = requests(&dir);
            !asked.is_empty()
        });
        let (id, request) = asked.remove(0);
        write_verdict(&dir, &id, &verdict(&request.hash, Judged::Good));
        request
    });
    let looked = ask(work.path(), "board", &request("a"), WAIT, POLL);
    assert_eq!(service.join().unwrap(), request("a"));
    assert_eq!(looked, Looked::Verdict(verdict("a", Judged::Good)));
    // The request went with its answer.
    assert_eq!(requests(work.path()), Vec::new());
    assert!(
        !work
            .path()
            .join(LOOK_DIR)
            .join("board.request.json")
            .exists()
    );
}

#[test]
fn a_verdict_that_doesnt_come_in_time_is_written_as_unjudged() {
    let work = tempfile::tempdir().unwrap();
    let looked = ask(work.path(), "board", &request("a"), POLL, POLL);
    let late = LookVerdict::unjudged("a", "its look wasn't judged in time");
    assert_eq!(looked, Looked::Verdict(late.clone()));
    assert_eq!(read_verdict(work.path(), "board"), Some(late));
    assert_eq!(requests(work.path()), Vec::new());
}

#[test]
fn a_look_that_cant_be_asked_for_is_skipped() {
    let work = tempfile::tempdir().unwrap();
    // A file where the desk's folder would be.
    let dir = work.path().join(LOOK_DIR);
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    std::fs::write(&dir, "").unwrap();
    assert_eq!(
        ask(work.path(), "board", &request("a"), WAIT, POLL),
        Looked::Skipped
    );
}

#[test]
fn a_verdict_that_cant_be_written_is_logged() {
    let _t = tracing_guard();
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().join(LOOK_DIR);
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    std::fs::write(&dir, "").unwrap();
    write_verdict(work.path(), "board", &verdict("a", Judged::Good));
    assert_eq!(read_verdict(work.path(), "board"), None);
}

#[test]
fn only_unanswered_requests_are_listed_in_order() {
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().join(LOOK_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let put = |name: &str, text: String| std::fs::write(dir.join(name), text).unwrap();
    let json = |hash: &str| serde_json::to_string(&request(hash)).unwrap();
    put("zeta.request.json", json("z"));
    put("alpha.request.json", json("a"));
    put("beta.request.json", json("b"));
    put("broken.request.json", "not JSON".to_string());
    put("notes.txt", "nothing".to_string());
    // One that can't be read is none.
    std::fs::create_dir_all(dir.join("folder.request.json")).unwrap();
    // Beta's verdict answers it; alpha's is for an older file.
    put(
        "alpha.verdict.json",
        serde_json::to_string(&verdict("old", Judged::Good)).unwrap(),
    );
    put(
        "beta.verdict.json",
        serde_json::to_string(&verdict("b", Judged::Good)).unwrap(),
    );
    let listed: Vec<String> = requests(work.path())
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(listed, ["alpha", "zeta"]);
    // A verdict that isn't JSON is none.
    put("zeta.verdict.json", "{".to_string());
    assert_eq!(read_verdict(work.path(), "zeta"), None);
}

#[test]
fn polish_rides_along_and_is_kept_only_with_a_panel_nothing_blocks() {
    let polish = vec!["heading: `summary` repeats its card's title.".to_string()];
    // A repair keeps no polish: it isn't kept with the panel.
    let repair = LookVerdict {
        polish: polish.clone(),
        ..verdict("a", Judged::Repair)
    };
    assert!(repair.polish_notes().is_empty());
    // A panel with only polish is good: nothing to repair, its polish kept.
    let good = LookVerdict {
        problems: Vec::new(),
        polish: polish.clone(),
        ..verdict("a", Judged::Good)
    };
    assert_eq!(good.polish_notes(), polish.as_slice());
    assert!(LookVerdict::unjudged("a", "late").polish_notes().is_empty());
    // A verdict is read back as it was left.
    let work = tempfile::tempdir().unwrap();
    let judged = LookVerdict {
        hash: panel_hash("{}"),
        ..good
    };
    write_verdict(work.path(), "board", &judged);
    assert_eq!(read_verdict(work.path(), "board"), Some(judged));
    assert_eq!(read_verdict(work.path(), "other"), None);
    // An older verdict, written before polish was kept, still reads.
    let older = r#"{"hash": "h", "judged": "good", "problems": [], "summary": "Fine."}"#;
    std::fs::write(work.path().join(LOOK_DIR).join("old.verdict.json"), older).unwrap();
    assert!(read_verdict(work.path(), "old").unwrap().polish.is_empty());
}

#[test]
fn an_id_that_is_no_panels_reads_and_writes_nothing_outside_the_desk() {
    let _t = tracing_guard();
    let work = tempfile::tempdir().unwrap();
    let inside = work.path().join("a/b");
    std::fs::create_dir_all(&inside).unwrap();
    let escape = "../../x";
    assert_eq!(
        ask(&inside, escape, &request("a"), WAIT, POLL),
        Looked::Skipped
    );
    write_verdict(&inside, escape, &verdict("a", Judged::Good));
    assert_eq!(read_verdict(&inside, escape), None);
    assert!(!work.path().join("x.request.json").exists());
    assert!(!work.path().join("x.verdict.json").exists());
    assert!(!inside.join(LOOK_DIR).exists(), "nothing is written at all");
}

#[test]
fn a_repair_is_unrepaired_until_the_panel_is_written_again() {
    let work = tempfile::tempdir().unwrap();
    assert_eq!(unrepaired(work.path(), "board", "a"), None, "no look yet");
    let hash = panel_hash("a");
    write_verdict(work.path(), "board", &verdict(&hash, Judged::Repair));
    let blocking = unrepaired(work.path(), "board", "a").unwrap();
    assert_eq!(blocking, ["The badge fills the panel's height."]);
    assert_eq!(unrepaired(work.path(), "board", "b"), None, "written again");
    write_verdict(work.path(), "board", &verdict(&hash, Judged::Good));
    assert_eq!(
        unrepaired(work.path(), "board", "a"),
        None,
        "nothing blocks it"
    );
}
