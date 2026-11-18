//! A repair that changed nothing on the same model ends the loop; one that
//! fixed part of it, failed differently or ran on another model carries on.

use panel_spec::contract::Off;
use polywright_core::TaskId;

use super::*;
use crate::tests::kinds::key;

/// A length problem off the way `off`, having found `found`.
fn length(found: &str, off: Option<Off>) -> RepairDiff {
    RepairDiff {
        check: "audio@1 the whole file".to_owned(),
        expected: "a sound of about 45 s (within 10%, 40.5-49.5 s)".to_owned(),
        found: found.to_owned(),
        repair_hint: "make it again at the spec's length".to_owned(),
        file: Some("audio-1.wav".to_owned()),
        params: vec!["seconds".to_owned()],
        off,
    }
}

/// A loop problem.
fn not_a_loop() -> RepairDiff {
    RepairDiff {
        check: "audio@1 the whole file".to_owned(),
        expected: "a sound that loops seamlessly".to_owned(),
        found: "one whose end doesn't meet its start".to_owned(),
        repair_hint: "make it again as a seamless loop".to_owned(),
        file: None,
        params: vec!["loop".to_owned()],
        off: None,
    }
}

/// A repair whose attempts came back with `failures`, one repair sent for
/// each after the first.
fn repair(failures: Vec<Vec<RepairDiff>>) -> Repair {
    let failures: Vec<Failure> = failures
        .into_iter()
        .enumerate()
        .map(|(n, diffs)| Failure {
            late: false,
            task: TaskId(format!("t{n}")),
            diffs,
        })
        .collect();
    let repairs = (1..failures.len())
        .map(|n| TaskId(format!("t{n}")))
        .collect();
    Repair {
        item: key("sound/theme"),
        slot: "audio".to_owned(),
        agent: "composer".to_owned(),
        asked: "A 45 s theme".to_owned(),
        failures,
        repairs,
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    }
}

/// The same model, by name.
fn on(model: &str) -> (Option<String>, Option<String>) {
    (Some(model.to_owned()), Some(model.to_owned()))
}

#[test]
fn a_repair_that_comes_back_off_the_same_way_on_the_same_model_changed_nothing() {
    let first = vec![length("one of 55.0 s", Some(Off::Over))];
    let again = vec![length("one of 62.7 s", Some(Off::Over))];
    assert!(stalled(
        &repair(vec![first.clone(), again.clone()]),
        on("pro")
    ));
    // A model that is not known counts as the same.
    let unknown = (None, Some("pro".to_owned()));
    assert!(stalled(
        &repair(vec![first.clone(), again.clone()]),
        unknown
    ));
    // Another model may well do better: it carries on.
    let moved = (Some("clip".to_owned()), Some("pro".to_owned()));
    assert!(!stalled(&repair(vec![first.clone(), again.clone()]), moved));
    // Off the other way is a different shortfall.
    let under = vec![length("one of 30.8 s", Some(Off::Under))];
    assert!(!stalled(&repair(vec![first.clone(), under]), on("pro")));
    // The first attempt alone has nothing before it.
    assert!(!stalled(&repair(vec![first.clone()]), on("pro")));
    assert!(!stalled(&repair(Vec::new()), on("pro")));
    // At the cap, the cap says why it stopped.
    let capped = vec![first.clone(), again.clone(), again.clone(), again.clone()];
    assert!(!stalled(&repair(capped), on("pro")));
}

#[test]
fn a_repair_that_fixed_part_of_it_or_failed_differently_carries_on() {
    let both = vec![length("one of 55.0 s", Some(Off::Over)), not_a_loop()];
    let part = vec![not_a_loop()];
    assert!(!stalled(&repair(vec![both, part.clone()]), on("pro")));
    // Unmeasured findings are the same only when they found the same.
    assert!(stalled(
        &repair(vec![part.clone(), part.clone()]),
        on("pro")
    ));
    let other = vec![length("one of 55.0 s", None)];
    let different = vec![length("one of 60.0 s", None)];
    assert!(!stalled(&repair(vec![other, different]), on("pro"))); // A measured finding and one found in words are different problems.
    let measured = vec![length("one of 55.0 s", Some(Off::Over))];
    let worded = vec![length("one of 55.0 s", None)];
    assert!(!stalled(&repair(vec![measured, worded]), on("pro")));
}

#[test]
fn a_repair_is_compared_with_the_attempt_it_followed_not_one_that_landed_late() {
    // The first ask and repair t1 came back the same; a repair from before
    // landed late between them, differently, while t1 was out.
    let same = vec![not_a_loop()];
    let mut held = repair(vec![same.clone(), same.clone()]);
    held.failures.insert(
        1,
        Failure {
            task: TaskId("late".to_owned()),
            diffs: vec![length("one of 55.0 s", Some(Off::Over))],
            late: true,
        },
    );
    held.repairs.insert(0, TaskId("late".to_owned()));
    assert!(stalled(&held, on("pro")));
    // A first ask is no repair.
    let mut fresh = repair(vec![same.clone(), same.clone()]);
    fresh.repairs.clear();
    assert!(!stalled(&fresh, on("pro")));
}

#[test]
fn a_reason_said_as_a_sentence_loses_its_own_full_stop() {
    let stop = crate::mend::Stop::from("Not started, so nothing was spent. ".to_owned());
    assert_eq!(stop.why, "Not started, so nothing was spent");
    assert_eq!(
        crate::mend::Stop::from("its task belongs to no conversation".to_owned()).why,
        "its task belongs to no conversation"
    );
}

#[test]
fn only_a_repeated_length_miss_says_the_model_made_this_length_before() {
    use polywright_core::capability::limits::Landed;
    use polywright_core::clock::Timestamp;
    let landed = || {
        let take = Landed {
            asked: 45.0,
            made: 48.17,
            at: Timestamp::now(),
        };
        Some(("tune-pro".to_owned(), take))
    };
    // The same shortfall twice that is no length miss, on a model with a
    // landed take at the part's length: the reason alone.
    let looped = repair(vec![vec![not_a_loop()], vec![not_a_loop()]]);
    assert_eq!(stalled_reason(&looped, landed()), STALLED);
    // A length miss: the words follow; with no landed take, they don't.
    let long = |found: &str| length(found, Some(Off::Over));
    let missed = repair(vec![vec![long("one of 62.7 s")], vec![long("one of 63 s")]]);
    assert_eq!(
        stalled_reason(&missed, landed()),
        format!(
            "{STALLED}; tune-pro made this length before (48.2 s when asked for 45 s) and missed \
             it this time"
        )
    );
    assert_eq!(stalled_reason(&missed, None), STALLED);
}
