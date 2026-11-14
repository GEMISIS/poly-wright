//! Working the jobs out again: an id that stands for a job is kept, and
//! what covers the job with it.

use super::*;

/// A job with its own commands, title and kind, so no two of these restate
/// each other by chance.
fn distinct(id: &str, commands: &[&str]) -> Job {
    Job {
        id: id.to_string(),
        title: format!("Title of {id}"),
        kinds: vec![format!("kind-{id}")],
        files: Vec::new(),
        agents: Vec::new(),
        commands: commands.iter().map(ToString::to_string).collect(),
        ..job(id, Need::Panel)
    }
}

/// The jobs as they were, each panel covering the jobs it was said to.
fn kept(jobs: Vec<Job>, covers: &[(&str, &[&str])]) -> Jobs {
    Jobs {
        jobs,
        offered: Seen {
            kinds: vec!["old".to_string()],
            agents: Vec::new(),
        },
        covers: covers
            .iter()
            .map(|(panel, jobs)| {
                (
                    panel.to_string(),
                    jobs.iter().map(ToString::to_string).collect(),
                )
            })
            .collect(),
        ..Jobs::default()
    }
}

/// `jobs` worked out again over `old`, and the ids that came back.
fn again(old: Jobs, jobs: Vec<Job>) -> (Jobs, Vec<String>) {
    let derived = JobsDerived {
        jobs,
        notes: "n".to_string(),
    };
    let jobs = Jobs::derived_again(derived, Seen::default(), old);
    let ids = jobs.jobs.iter().map(|job| job.id.clone()).collect();
    (jobs, ids)
}

#[test]
fn a_rederivation_that_renames_jobs_with_the_same_commands_keeps_the_old_ids() {
    let old = kept(
        vec![
            distinct("run", &["make run"]),
            distinct("test", &["make", "make test"]),
        ],
        &[("runner", &["run"]), ("tester", &["test"])],
    );
    let mut run = distinct("play", &["make run"]);
    run.title = "Another title".to_string();
    let mut test = distinct("run-the-tests", &["make test", "make"]);
    test.kinds = Vec::new();
    let (jobs, ids) = again(old.clone(), vec![run, test]);
    assert_eq!(ids, ["run", "test"]);
    assert_eq!(jobs.covers, old.covers);
    assert_eq!(jobs.offered, old.offered);
    assert!(jobs.problems().is_empty());
    assert_eq!(jobs.notes, "n");
}

#[test]
fn a_rederivation_that_renames_jobs_with_the_same_title_keeps_the_old_ids() {
    let old = kept(vec![distinct("tune", &[])], &[("tuner", &["tune"])]);
    let mut renamed = distinct("adjust", &[]);
    renamed.title = "  TITLE of tune ".to_string();
    renamed.kinds = Vec::new();
    let (jobs, ids) = again(old.clone(), vec![renamed]);
    assert_eq!(ids, ["tune"]);
    assert_eq!(jobs.covers, old.covers);
}

#[test]
fn a_rederivation_that_renames_jobs_with_the_same_kinds_files_and_agents_keeps_the_old_ids() {
    let mut first = distinct("edit", &[]);
    first.files = vec!["a.txt".to_string()];
    first.agents = vec!["maker".to_string()];
    let old = kept(vec![first.clone()], &[("editor", &["edit"])]);
    let mut renamed = first.clone();
    renamed.id = "change".to_string();
    renamed.title = "Something else".to_string();
    let (jobs, ids) = again(old.clone(), vec![renamed.clone()]);
    assert_eq!(ids, ["edit"]);
    assert_eq!(jobs.covers, old.covers);
    // Another need is another job.
    renamed.need = Need::Agent;
    assert_eq!(again(old, vec![renamed.clone()]).1, ["change"]);
    // Naming nothing is not the same job.
    let bare = Job::default();
    for rule in Restates::ALL {
        assert!(!bare.restates_by(&Job::default(), rule));
    }
    assert!(!bare.restates_by(&first, Restates::Holds));
    assert!(renamed.restates_by(
        &Job {
            need: Need::Agent,
            ..first
        },
        Restates::Holds
    ));
}

#[test]
fn a_derived_id_an_old_job_or_covers_names_is_kept() {
    // Issue #358's own record: the job is `play-and-files`, and its panel
    // covers `run-game`. The deriver comes back with `run-game`.
    let old = kept(
        vec![distinct("play-and-files", &["make run"])],
        &[("runner", &["run-game"])],
    );
    let (jobs, ids) = again(old.clone(), vec![distinct("run-game", &["make run"])]);
    assert_eq!(ids, ["run-game"]);
    assert_eq!(jobs.covers, old.covers);
    // An id an old job has is that job, whatever else changed.
    let (_, ids) = again(old, vec![distinct("play-and-files", &["make other"])]);
    assert_eq!(ids, ["play-and-files"]);
}

#[test]
fn two_old_jobs_with_one_command_keep_their_own_ids_by_their_titles() {
    let old = kept(
        vec![
            distinct("run-game", &["make run"]),
            distinct("playtest", &["make run"]),
        ],
        &[("a", &["run-game"]), ("b", &["playtest"])],
    );
    // Derived under new ids, in the other order, with the old titles.
    let (jobs, ids) = again(
        old.clone(),
        vec![
            distinct("n-playtest", &["make run"]),
            distinct("n-run", &["make run"]),
        ],
    );
    // The commands tie and these titles match nothing: nothing is matched.
    assert_eq!(ids, ["n-playtest", "n-run"]);
    assert!(jobs.covers.is_empty());
    let mut again_titles = vec![
        distinct("n-playtest", &["make run"]),
        distinct("n-run", &["make run"]),
    ];
    again_titles[0].title = "Title of playtest".to_string();
    again_titles[1].title = "Title of run-game".to_string();
    let (jobs, ids) = again(old.clone(), again_titles);
    assert_eq!(ids, ["playtest", "run-game"]);
    assert_eq!(jobs.covers, old.covers);
}

#[test]
fn a_tie_no_rule_settles_matches_nothing() {
    let mut first = distinct("run-game", &["make run"]);
    first.kinds = vec!["level".to_string()];
    let mut second = distinct("playtest", &["make run"]);
    second.kinds = vec!["level".to_string()];
    let old = kept(
        vec![first, second],
        &[("a", &["run-game"]), ("b", &["playtest"])],
    );
    let mut one = distinct("n1", &["make run"]);
    one.kinds = vec!["level".to_string()];
    let mut two = distinct("n2", &["make run"]);
    two.kinds = vec!["level".to_string()];
    let (jobs, ids) = again(old, vec![one, two]);
    assert_eq!(ids, ["n1", "n2"]);
    assert!(jobs.covers.is_empty());
}

#[test]
fn two_old_jobs_on_one_kind_keep_their_own_ids_by_their_titles() {
    let on_level = |id: &str| Job {
        kinds: vec!["level".to_string()],
        ..distinct(id, &[])
    };
    let old = kept(
        vec![on_level("create-level"), on_level("playtest-level")],
        &[("a", &["create-level"]), ("b", &["playtest-level"])],
    );
    let mut first = on_level("n1");
    first.title = "Title of playtest-level".to_string();
    let mut second = on_level("n2");
    second.title = "Title of create-level".to_string();
    let (jobs, ids) = again(old.clone(), vec![first, second]);
    assert_eq!(ids, ["playtest-level", "create-level"]);
    assert_eq!(jobs.covers, old.covers);
}

#[test]
fn titles_are_compared_as_they_are_shown() {
    let old = kept(
        vec![Job {
            title: "Run the game.".to_string(),
            ..distinct("run", &[])
        }],
        &[("a", &["run"])],
    );
    let echoed = Job {
        title: " run the GAME ".to_string(),
        kinds: Vec::new(),
        ..distinct("n", &[])
    };
    assert_eq!(again(old, vec![echoed]).1, ["run"]);
}

#[test]
fn commands_are_compared_with_their_white_space_collapsed() {
    let old = kept(vec![distinct("run", &["cmake  --build\tout"])], &[]);
    let echoed = distinct("n", &[" cmake --build out "]);
    assert_eq!(again(old, vec![echoed]).1, ["run"]);
}

#[test]
fn what_covers_is_cleaned_against_the_ids_the_list_ends_with() {
    // `x` is named by covers, so the derived `x` stays as it is; `old` is
    // no job any more, so what names it goes, and `q` with it.
    let old = kept(
        vec![distinct("old", &["one"])],
        &[("p", &["x", "old"]), ("q", &["old"])],
    );
    let (jobs, ids) = again(old, vec![distinct("x", &["one"])]);
    assert_eq!(ids, ["x"]);
    assert_eq!(
        jobs.covers,
        BTreeMap::from([("p".to_string(), vec!["x".to_string()])])
    );
}

#[test]
fn the_jobs_told_again_name_only_ids_that_are_jobs() {
    let old = kept(
        vec![distinct("a", &["one"])],
        &[("p", &["a", "stale"]), ("q", &["stale"])],
    );
    let text = old.again_text();
    assert!(text.ends_with("\nPanel p covers: a."), "{text}");
    assert!(
        !text.contains("stale") && !text.contains("Panel q"),
        "{text}"
    );
}

#[test]
fn a_job_that_is_gone_loses_its_place_in_covers() {
    let old = kept(
        vec![distinct("a", &["one"]), distinct("b", &["two"])],
        &[("both", &["a", "b"]), ("only-b", &["b"])],
    );
    let (jobs, ids) = again(old, vec![distinct("a", &["one"])]);
    assert_eq!(ids, ["a"]);
    // The panel left with nothing is dropped: nothing reads it.
    assert_eq!(
        jobs.covers,
        BTreeMap::from([("both".to_string(), vec!["a".to_string()])])
    );
}

#[test]
fn a_new_job_keeps_its_own_id_and_is_the_only_one_without_cover() {
    let old = kept(vec![distinct("a", &["one"])], &[("p", &["a"])]);
    let (jobs, ids) = again(
        old,
        vec![distinct("fresh", &["two"]), distinct("a", &["one"])],
    );
    assert_eq!(ids, ["fresh", "a"]);
    let covered: Vec<&String> = jobs.covers.values().flatten().collect();
    assert_eq!(covered, ["a"]);
}

#[test]
fn two_derived_jobs_restating_one_old_job_give_it_to_the_one_the_next_rule_picks() {
    let old = kept(vec![distinct("a", &["one"])], &[("p", &["a"])]);
    let mut first = distinct("first", &["one"]);
    first.title = "Title of a".to_string();
    let (jobs, ids) = again(old.clone(), vec![distinct("second", &["one"]), first]);
    // The commands tie; the title tells them apart; the other keeps its id.
    assert_eq!(ids, ["second", "a"]);
    assert!(jobs.problems().is_empty());
    // A tie nothing settles gives the id to neither.
    let (_, ids) = again(
        old,
        vec![distinct("one", &["one"]), distinct("two", &["one"])],
    );
    assert_eq!(ids, ["one", "two"]);
}

#[test]
fn a_would_be_collision_keeps_both_ids_as_derived() {
    // The old id is the new list's too, for another job.
    let old = kept(vec![distinct("a", &["one"])], &[("p", &["a"])]);
    let (jobs, ids) = again(old, vec![distinct("x", &["one"]), distinct("a", &["two"])]);
    assert_eq!(ids, ["x", "a"]);
    assert!(jobs.problems().is_empty());
    // Two derived jobs of one id are the deriver's own fault, and stay.
    let old = kept(vec![distinct("a", &["one"])], &[]);
    let (jobs, ids) = again(old, vec![distinct("d", &["one"]), distinct("d", &["one"])]);
    assert_eq!(ids, ["d", "d"]);
    assert_eq!(jobs.problems().len(), 1);
}

#[test]
fn the_strongest_evidence_across_all_the_jobs_goes_first() {
    // The first derived job shares only a title with the first old job; the
    // second shares its commands. Commands win, so the title match falls to
    // nothing it can still reach.
    let mut first_old = distinct("a", &["one"]);
    first_old.title = "Same".to_string();
    let old = kept(vec![first_old, distinct("b", &["two"])], &[]);
    let mut titled = distinct("n1", &["zzz"]);
    titled.title = "same".to_string();
    let (_, ids) = again(old, vec![titled, distinct("n2", &["one"])]);
    assert_eq!(ids, ["n1", "a"]);
}

#[test]
fn the_jobs_there_are_told_with_their_covers() {
    let old = kept(
        vec![distinct("a", &["one"])],
        &[("p", &["a"]), ("empty", &[])],
    );
    let text = old.again_text();
    assert!(text.starts_with("- a ("), "{text}");
    assert!(text.ends_with("\nPanel p covers: a."), "{text}");
    assert!(!text.contains("empty"));
}
