//! The look desk: a writer's look asks once, waits for its verdict, and
//! answers the same file the same way every time.

use std::time::Duration;

use polywright_testkit::{tracing_guard, wait_until};

use super::*;

/// A finding about the main component, saying `problem`.
pub(crate) fn found(problem: &str) -> LookFinding {
    LookFinding {
        component: "main".to_owned(),
        action: Action::Rearrange,
        pack: None,
        problem: problem.to_owned(),
        fix: "Fix it.".to_owned(),
        not_doable: None,
    }
}

/// What the last look at panel `id` in `work` leaves blocking
/// ([`LookVerdict::left`]).
fn unrepaired(work: &Path, id: &str) -> Option<Vec<LookFinding>> {
    read_verdict(work, id).and_then(|verdict| verdict.left())
}

fn request(hash: &str) -> LookRequest {
    LookRequest {
        hash: hash.to_string(),
        title: "Board".to_string(),
        description: "Every card.".to_string(),
        brief: "A board of every card.".to_string(),
        round: 0,
        repairing: Vec::new(),
    }
}

/// `request(hash)` as the desk asks it: its first look.
fn first(hash: &str) -> LookRequest {
    LookRequest {
        round: 1,
        ..request(hash)
    }
}

#[test]
fn a_request_is_left_only_for_a_look_still_to_be_had() {
    let work = tempfile::tempdir().unwrap();
    // A first look, left as such.
    let placed = place(work.path(), "board", &request("a")).asked().unwrap();
    assert_eq!(placed, first("a"));
    // The file judged already: its verdict, and nothing left.
    write_verdict(work.path(), "board", &verdict("a", Judged::Repair));
    let answered = place(work.path(), "board", &request("a"));
    assert_eq!(answered, Placed::Answered(verdict("a", Judged::Repair)));
    assert_eq!(answered.asked(), None);
    // Its looks spent: none.
    let spent = LookVerdict {
        round: MOST_LOOKS,
        ..verdict("a", Judged::Repair)
    };
    write_verdict(work.path(), "board", &spent);
    assert_eq!(place(work.path(), "board", &request("b")).asked(), None);
}

#[test]
fn a_verdict_for_a_workspace_that_is_gone_makes_nothing() {
    // A look that ended after its task's copy was closed.
    let parent = tempfile::tempdir().unwrap();
    let work = parent.path().join("task_d");
    write_verdict(&work, "board", &verdict("a", Judged::Good));
    assert!(!work.exists());
    assert_eq!(read_verdict(&work, "board"), None);
}

fn verdict(hash: &str, judged: Judged) -> LookVerdict {
    LookVerdict {
        hash: hash.to_string(),
        judged,
        problems: vec![found("The badge fills the panel's height.")],
        polish: Vec::new(),
        summary: "The toolbar is stretched.".to_string(),
        round: 1,
        repairing: Vec::new(),
        brief: String::new(),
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
fn a_judged_file_gets_its_verdict_again_and_a_changed_one_a_look_only_while_looks_remain() {
    let work = tempfile::tempdir().unwrap();
    write_verdict(work.path(), "board", &verdict("a", Judged::Good));
    let again = ask(work.path(), "board", &request("a"), WAIT, POLL);
    assert_eq!(again, Looked::Verdict(verdict("a", Judged::Good)));
    // Changed after its look passed: not known to be the panel that
    // passed, so it is looked at once more, with nothing to check again.
    let good = LookVerdict {
        problems: Vec::new(),
        ..verdict("a", Judged::Good)
    };
    write_verdict(work.path(), "board", &good);
    let asked = place(work.path(), "board", &request("b")).asked().unwrap();
    assert_eq!((asked.round, asked.repairing.len()), (2, 0));
    // Its looks spent, or its last look unable to judge it: none more.
    let spent = LookVerdict {
        round: MOST_LOOKS,
        ..good
    };
    for last in [spent, LookVerdict::unjudged("a", "late")] {
        let fresh = tempfile::tempdir().unwrap();
        write_verdict(fresh.path(), "board", &last);
        let changed = ask(fresh.path(), "board", &request("b"), WAIT, POLL);
        assert_eq!(changed, Looked::Skipped);
        assert_eq!(requests(fresh.path()), Vec::new());
    }
}

#[test]
fn a_repaired_panel_is_looked_at_once_more_told_what_to_check() {
    // Live run 5's level-maps: its look found three problems, its writer
    // wrote it again, and it was never looked at again, so "repaired"
    // meant only "written again".
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().to_path_buf();
    write_verdict(work.path(), "board", &verdict("a", Judged::Repair));
    let service = std::thread::spawn(move || {
        let mut asked = Vec::new();
        wait_until("the second look is asked for", &mut || {
            asked = requests(&dir);
            !asked.is_empty()
        });
        let (id, request) = asked.remove(0);
        let still = LookVerdict {
            round: request.round,
            repairing: request.repairing.clone(),
            ..verdict(&request.hash, Judged::Repair)
        };
        write_verdict(&dir, &id, &still);
        request
    });
    let looked = ask(work.path(), "board", &request("b"), WAIT, POLL);
    let asked = service.join().unwrap();
    assert_eq!(asked.round, 2);
    assert_eq!(
        asked.repairing,
        [found("The badge fills the panel's height.")]
    );
    let Looked::Verdict(second) = looked else {
        panic!("it was looked at again");
    };
    assert_eq!((second.judged, second.round), (Judged::Repair, 2));
    // Still blocked after its last look (live run 12's level editor was
    // flagged after its second): it stays unrepaired, and a file written
    // after it is not looked at.
    assert_eq!(MOST_LOOKS, 3);
    let last = LookVerdict {
        round: MOST_LOOKS,
        ..verdict("c", Judged::Repair)
    };
    write_verdict(work.path(), "board", &last);
    assert_eq!(
        unrepaired(work.path(), "board"),
        Some(vec![found("The badge fills the panel's height.")])
    );
    assert_eq!(
        ask(work.path(), "board", &request("d"), WAIT, POLL),
        Looked::Skipped
    );
    // A verdict from before rounds were kept reads as a first look.
    let older = serde_json::json!({"hash": "h", "judged": "repair", "problems": [found("x")], "summary": ""}).to_string();
    std::fs::write(work.path().join(LOOK_DIR).join("old.verdict.json"), older).unwrap();
    let late = ask(work.path(), "old", &request("i"), POLL, POLL);
    let Looked::Verdict(late) = late else {
        panic!("it was asked for");
    };
    assert_eq!((late.round, late.repairing.clone()), (2, vec![found("x")]));
    // That look came too late to judge: what the first found stays.
    assert_eq!(unrepaired(work.path(), "old"), Some(vec![found("x")]));
    // A verdict whose findings are sentences, not fields, is no verdict.
    let prose = r#"{"hash": "h", "judged": "repair", "problems": ["x"], "summary": ""}"#;
    std::fs::write(work.path().join(LOOK_DIR).join("prose.verdict.json"), prose).unwrap();
    assert_eq!(read_verdict(work.path(), "prose"), None);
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
    assert_eq!(service.join().unwrap(), first("a"));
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
    let late = LookVerdict::unjudged("a", "its look wasn't judged in time").answering(&first("a"));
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
    let polish = vec![found("`summary` repeats its card's title.")];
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
fn a_repair_is_unrepaired_until_a_look_finds_it_gone() {
    let work = tempfile::tempdir().unwrap();
    assert_eq!(unrepaired(work.path(), "board"), None, "no look yet");
    let hash = panel_hash("a");
    write_verdict(work.path(), "board", &verdict(&hash, Judged::Repair));
    let blocking = unrepaired(work.path(), "board").unwrap();
    assert_eq!(blocking, [found("The badge fills the panel's height.")]);
    assert_eq!(
        blocking[0].said(),
        "`main`: The badge fills the panel's height. Fix: Fix it."
    );
    // Written again but not looked at: not known to be repaired.
    assert_eq!(unrepaired(work.path(), "board"), Some(blocking));
    write_verdict(work.path(), "board", &verdict(&hash, Judged::Good));
    assert_eq!(unrepaired(work.path(), "board"), None, "nothing blocks it");
    // An unjudged first look leaves nothing to repair.
    write_verdict(work.path(), "board", &LookVerdict::unjudged(&hash, "late"));
    assert_eq!(unrepaired(work.path(), "board"), None);
}

#[test]
fn a_panel_no_look_judged_as_written_is_owed_one_while_one_can_be_had_and_says_why_not() {
    let work = tempfile::tempdir().unwrap();
    let (looked, now) = (panel_hash("a"), panel_hash("b"));
    // Never looked at: owed its first look, and not known to be ready.
    assert_eq!(owed(work.path(), "board", &now), Some(String::new()));
    assert_eq!(
        standing(work.path(), "board", &now),
        Standing::Unlooked {
            found: Vec::new(),
            why: NEVER_LOOKED.to_string()
        }
    );
    // Its first look found it blocked, and it was written again: owed one,
    // told what the panel is for as that look was.
    let sent = LookVerdict {
        brief: "Every card.".to_string(),
        ..verdict(&looked, Judged::Repair)
    };
    write_verdict(work.path(), "board", &sent);
    assert_eq!(
        owed(work.path(), "board", &now),
        Some("Every card.".to_string())
    );
    assert_eq!(
        owed(work.path(), "board", &looked),
        None,
        "the file it judged"
    );
    assert_eq!(
        standing(work.path(), "board", &looked),
        Standing::Unrepaired(sent.problems.clone())
    );
    // Not taken, it is not looked at again, and says no look was asked for.
    let stands = |verdict: &LookVerdict| {
        write_verdict(work.path(), "board", verdict);
        match standing(work.path(), "board", &now) {
            Standing::Unlooked { why, found } => (why, found),
            other => panic!("{other:?}"),
        }
    };
    let why = |verdict: &LookVerdict| stands(verdict).0;
    assert_eq!(why(&sent), LOOK_UNASKED);
    // Its looks spent: none owed.
    let last = LookVerdict {
        round: MOST_LOOKS,
        ..sent.clone()
    };
    assert_eq!(why(&last), LOOKS_SPENT);
    assert_eq!(owed(work.path(), "board", &now), None);
    // The look after its repair could not judge it: none owed, and why.
    let late =
        LookVerdict::unjudged(&looked, "its look wasn't judged in time.").answering(&LookRequest {
            round: 2,
            repairing: sent.problems.clone(),
            ..first(&looked)
        });
    assert_eq!(
        why(&late),
        "Its last look couldn't judge it: its look wasn't judged in time."
    );
    assert_eq!(owed(work.path(), "board", &now), None);
    // A first look that couldn't judge it leaves nothing found, and the
    // panel still not known to be ready, on the very file it was asked of.
    let first_late = LookVerdict::unjudged(&now, "no camera");
    assert_eq!(
        stands(&first_late),
        (
            "Its last look couldn't judge it: no camera.".to_string(),
            Vec::new()
        )
    );
    assert_eq!(owed(work.path(), "board", &now), None);
}

#[test]
fn only_a_look_that_passed_the_panel_as_finally_written_leaves_it_ready() {
    // The magic-demo Gameplay panel: its summary called it ready to use
    // though no look had passed it.
    let work = tempfile::tempdir().unwrap();
    let (looked, now) = (panel_hash("a"), panel_hash("b"));
    let good = LookVerdict {
        problems: Vec::new(),
        ..verdict(&looked, Judged::Good)
    };
    write_verdict(work.path(), "board", &good);
    assert_eq!(standing(work.path(), "board", &looked), Standing::Passed);
    // Written again after its look passed: not known either way, and owed
    // a look while looks remain.
    assert_eq!(
        standing(work.path(), "board", &now),
        Standing::Unlooked {
            found: Vec::new(),
            why: LOOK_UNASKED.to_string()
        }
    );
    assert_eq!(owed(work.path(), "board", &now), Some(String::new()));
    let spent = LookVerdict {
        round: MOST_LOOKS,
        ..good
    };
    write_verdict(work.path(), "board", &spent);
    assert_eq!(owed(work.path(), "board", &now), None);
    assert_eq!(
        standing(work.path(), "board", &now),
        Standing::Unlooked {
            found: Vec::new(),
            why: LOOKS_SPENT.to_string()
        }
    );
}
