use super::*;

mod again;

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
        no_command: String::new(),
    }
}

#[test]
fn a_job_with_no_command_yet_says_why_and_needs_no_panel() {
    let run = Job {
        id: "run".to_string(),
        title: "Run".to_string(),
        no_command: " no project file names a run line. ".to_string(),
        ..Job::default()
    };
    assert_eq!(run.commandless(), Some("no project file names a run line."));
    // A job with a command, or one that runs none, has no such reason.
    let named = Job {
        id: "start".to_string(),
        commands: vec!["npm start".to_string()],
        ..run.clone()
    };
    assert_eq!(named.commandless(), None);
    assert_eq!(job("tune", Need::Panel).commandless(), None);
    let jobs = Jobs {
        jobs: vec![run, named, job("tune", Need::Panel)],
        ..Jobs::default()
    };
    let ids: Vec<&str> = jobs.panel_jobs().map(|job| job.id.as_str()).collect();
    assert_eq!(ids, ["start", "tune"]);
    assert!(
        jobs.text().starts_with(
            "- run (occasional, needs a panel): Run. No command yet: no project file names a \
             run line, so no panel or Run button is planned for it.\n"
        ),
        "{}",
        jobs.text()
    );
}

#[test]
fn a_job_with_no_command_that_works_on_items_keeps_its_panel_with_no_run_button() {
    // Review of #308: a playtest that works on levels and starts their
    // designer lost its panel along with its Run button.
    let playtest = Job {
        id: "playtest-level".to_string(),
        title: "Playtest a level".to_string(),
        kinds: vec!["level".to_string()],
        agents: vec!["level-designer".to_string()],
        no_command: "no project file names a run line".to_string(),
        ..Job::default()
    };
    assert_eq!(
        playtest.commandless(),
        Some("no project file names a run line")
    );
    assert!(playtest.needs_panel());
    let files = Job {
        id: "edit".to_string(),
        files: vec!["notes.md".to_string()],
        no_command: "none".to_string(),
        ..Job::default()
    };
    assert!(files.needs_panel(), "a file is something a panel holds");
    let jobs = Jobs {
        jobs: vec![playtest],
        ..Jobs::default()
    };
    assert_eq!(jobs.panel_jobs().count(), 1);
    assert!(
        jobs.text().ends_with(
            "Kinds: level. Agents: level-designer. No command yet: no project file names a run \
             line, so no Run button is planned for it."
        ),
        "{}",
        jobs.text()
    );
}

#[test]
fn a_panel_job_that_names_nothing_has_no_command_even_with_no_reason_given() {
    // Review of #308: the deriver may leave `no_command` empty; a panel
    // job naming no command, kind, file or agent is still left out.
    let bare = Job {
        id: "run".to_string(),
        title: "Run".to_string(),
        ..Job::default()
    };
    assert_eq!(bare.commandless(), Some(NOTHING_NAMED));
    assert!(!bare.needs_panel());
    // A request to an agent naming nothing is not one.
    let ask = Job {
        need: Need::Agent,
        ..bare.clone()
    };
    assert_eq!(ask.commandless(), None);
    assert!(!ask.needs_panel());
    let jobs = Jobs {
        jobs: vec![bare],
        ..Jobs::default()
    };
    assert_eq!(jobs.panel_jobs().count(), 0);
    assert!(
        jobs.text().ends_with(
            "No command yet: nothing names the line it runs, so no panel or Run button is \
             planned for it."
        ),
        "{}",
        jobs.text()
    );
    // A jobs file saved before `no_command` was asked for still reads.
    let old: Jobs = serde_json::from_str(
        r#"{"jobs": [{"id": "run", "title": "Run", "need": "panel", "commands": ["make run"]}]}"#,
    )
    .unwrap();
    assert_eq!(old.jobs[0].no_command, "");
    assert_eq!(old.jobs[0].commandless(), None);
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
