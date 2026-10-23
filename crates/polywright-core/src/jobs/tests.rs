use super::*;

fn job(id: &str, need: Need) -> Job {
    Job {
        id: id.to_string(),
        title: format!("Do {id}"),
        what: "It comes round.".to_string(),
        frequency: Frequency::PerItem,
        need,
        kinds: vec!["enemy".to_string()],
        files: vec!["src/enemy.gd".to_string()],
        agents: vec!["sprite-artist".to_string()],
        commands: vec!["godot --headless".to_string()],
    }
}

#[test]
fn every_frequency_has_words() {
    let words: Vec<&str> = [
        Frequency::Constant,
        Frequency::Daily,
        Frequency::Weekly,
        Frequency::PerItem,
        Frequency::Occasional,
    ]
    .into_iter()
    .map(Frequency::words)
    .collect();
    assert_eq!(
        words,
        ["constant", "daily", "weekly", "per item", "occasional"]
    );
    assert_eq!(Frequency::default(), Frequency::Occasional);
    assert_eq!(Need::default(), Need::Panel);
}

#[test]
fn jobs_read_back_and_say_what_they_were_made_from() {
    let seen = Seen {
        kinds: vec!["enemy".to_string()],
        agents: vec!["sprite-artist".to_string()],
    };
    let derived = JobsDerived {
        jobs: vec![
            job("tune-enemy", Need::Panel),
            job("make-music", Need::Agent),
        ],
        notes: "Two jobs.".to_string(),
    };
    let jobs = Jobs::derived(derived, seen.clone());
    assert_eq!(jobs.seen, seen);
    assert_eq!(jobs.offered, seen);
    assert_eq!(jobs.notes, "Two jobs.");
    let ids: Vec<&str> = jobs.panel_jobs().map(|job| job.id.as_str()).collect();
    assert_eq!(ids, ["tune-enemy"]);
    let json = serde_json::to_string(&jobs).unwrap();
    assert_eq!(serde_json::from_str::<Jobs>(&json).unwrap(), jobs);
    assert!(json.contains(r#""frequency":"per_item""#), "{json}");
    assert!(json.contains(r#""need":"agent""#), "{json}");
    let later: Jobs = serde_json::from_str(r#"{"jobs": [], "later": 1}"#).unwrap();
    assert!(later.jobs.is_empty());
    assert!(serde_json::from_str::<JobsDerived>(r#"{"jobs": [], "x": 1}"#).is_err());
}

#[test]
fn the_list_reads_one_job_a_line() {
    let music = Job {
        id: "make-music".to_string(),
        title: "Make music.".to_string(),
        need: Need::Agent,
        ..Job::default()
    };
    let mut jobs = Jobs {
        jobs: vec![job("tune-enemy", Need::Panel), music],
        ..Jobs::default()
    };
    assert_eq!(
        jobs.text(),
        "- tune-enemy (per item, needs a panel): Do tune-enemy. It comes round. Kinds: enemy. \
         Files: src/enemy.gd. Agents: sprite-artist. Commands: godot --headless.\n\
         - make-music (occasional, a request to an agent): Make music."
    );
    jobs.notes = " Keep it small. ".to_string();
    assert!(jobs.text().ends_with("\nNotes: Keep it small."));
}

#[test]
fn a_list_with_bad_ids_or_no_titles_says_so() {
    let jobs = Jobs {
        jobs: vec![
            job("a", Need::Panel),
            job("a", Need::Panel),
            Job {
                id: "Bad Id".to_string(),
                ..Job::default()
            },
            Job {
                id: String::new(),
                title: "x".to_string(),
                ..Job::default()
            },
        ],
        ..Jobs::default()
    };
    assert_eq!(
        jobs.problems(),
        [
            "Two jobs are called \"a\".",
            "The job id \"Bad Id\" is not lowercase letters, digits and dashes.",
            "The job \"Bad Id\" has no title.",
            "The job id \"\" is not lowercase letters, digits and dashes.",
        ]
    );
    assert!(Jobs::default().problems().is_empty());
}

#[test]
fn what_was_added_since_is_named() {
    let then = Seen {
        kinds: vec!["enemy".to_string()],
        agents: vec!["coder".to_string()],
    };
    let now = Seen {
        kinds: vec!["enemy".to_string(), "spell".to_string()],
        agents: vec!["coder".to_string(), "sfx".to_string()],
    };
    assert_eq!(then.added_in(&now), ["the kind spell", "the agent sfx"]);
    assert!(now.added_in(&then).is_empty());
    assert_eq!(then.with(&now), now);
    assert_eq!(now.with(&then), now);
}
