//! The panel designer's panels read back from its copy: held to its scope
//! and checked again, fenced, their jobs kept, and said in its summary.

use chrono::Utc;
use polywright_backend::tools::{PanelFailed, PanelNamed};
use polywright_core::jobs::Jobs;
use polywright_core::landing::{FileChange as Landed, Lander};
use polywright_core::store::StateStore;
use polywright_core::task::TaskDisposition;
use polywright_core::{ConversationId, TaskId};

use super::*;
use crate::fence::NEW_PANELS_LINE;
use crate::look_desk::tests::found;
use crate::look_desk::{Judged, LookVerdict, write_verdict};
use crate::tests::kinds::with_story;
use crate::tests::support::{Rig, Unit};

/// A spec of the panel `id` that checks against the story's kinds.
pub(crate) fn shots_spec(id: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: Shots\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.field_grid\n    bind: {{ item: \"shot/opening\" }}\n    \
         controllers: [ctl.field_edit]\n"
    )
}

/// A designer's task record, its workspace at `workdir`, asking for the
/// new panels `new`.
pub(crate) fn designer_task(workdir: &Path, new: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_d".to_string()),
        conversation: Some(ConversationId("c1".to_string())),
        specialist: PANEL_DESIGNER.to_string(),
        title: "Shots".to_string(),
        instructions: "Make the shots panels.".to_string(),
        constraints: vec![format!("{NEW_PANELS_LINE}{new}.")],
        workdir: workdir.to_path_buf(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// The story's project, with the panel `locked` it already has.
pub(crate) fn unit() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let locked = panel::from_text(&shots_spec("locked")).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &locked).unwrap();
    rig.unit()
}

/// Write `text` as the panel `id`'s file in `work`.
pub(crate) fn put(work: &Path, id: &str, text: &str) {
    let path = panel::panel_path(work, PanelStorage::Committed, id);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn only_a_panel_file_written_or_changed_is_a_written_panel() {
    let at = |change: Landed| written_panel(&change);
    assert_eq!(
        at(Landed::Added(".polywright/panels/a.yaml".to_string())).as_deref(),
        Some("a")
    );
    assert_eq!(
        at(Landed::Modified(
            ".polywright/local/panels/b.yaml".to_string()
        ))
        .as_deref(),
        Some("b")
    );
    for path in [
        ".polywright/panels/a/data.json",
        ".polywright/panels/a.json",
        "docs/a.yaml",
    ] {
        assert_eq!(at(Landed::Added(path.to_string())), None, "{path}");
    }
    assert_eq!(
        at(Landed::Deleted(".polywright/panels/a.yaml".to_string())),
        None
    );
}

#[test]
fn a_designer_s_panels_are_held_to_its_scope_checked_fenced_and_said() {
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_d".to_string())).unwrap().dir;
    let record = designer_task(&work, "shots, broken, cut");
    put(&work, "shots", &shots_spec("shots"));
    put(
        &work,
        "broken",
        &shots_spec("broken").replace("field_grid", "nothing"),
    );
    put(&work, "cut", "panel_id: cut\ntitle: Cut\nlayout: [\n");
    put(
        &work,
        "locked",
        &shots_spec("locked").replace("Shots", "Mine"),
    );
    // Its look passed the panel as it was finally written.
    let text = std::fs::read_to_string(work.join(".polywright/panels/shots.yaml")).unwrap();
    let polish = LookVerdict {
        hash: crate::run_docs::RunDocs::new(&work).look_key(&text),
        judged: Judged::Good,
        problems: Vec::new(),
        polish: vec![found("Say Shots, not Items.")],
        summary: "Fine.".to_string(),
        round: 1,
        repairing: Vec::new(),
        brief: String::new(),
    };
    write_verdict(&work, "shots", &polish);
    let changed = |id: &str| format!(".polywright/panels/{id}.yaml");
    lander.set_changes(
        &record.id,
        vec![
            Landed::Added(changed("shots")),
            Landed::Added(changed("broken")),
            Landed::Added(changed("cut")),
            Landed::Modified(changed("locked")),
            Landed::Deleted(changed("gone")),
            Landed::Added("docs/shots.md".to_string()),
        ],
    );
    unit.rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    let designed = PanelsDesigned {
        panels: vec![
            PanelNamed {
                id: "shots".to_string(),
                title: "Shots".to_string(),
                jobs: vec!["frame-shot".to_string()],
            },
            PanelNamed {
                id: "broken".to_string(),
                title: "Broken".to_string(),
                jobs: vec!["never".to_string()],
            },
        ],
        failed: vec![
            PanelFailed {
                id: "later".to_string(),
                why: crate::refusals::WORKER_WITHOUT_OUTPUT.to_string(),
            },
            PanelFailed {
                id: "shots".to_string(),
                why: "it did not finish".to_string(),
            },
        ],
        notes: "The shots fill in as they are made.".to_string(),
        left_out: vec![entry(
            Some("shots"),
            "type",
            "the shot kind has no type field",
        )],
    };
    let mut result = TaskResult {
        summary: serde_json::to_string(&designed).unwrap(),
        ..TaskResult::default()
    };
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert_eq!(gathered.added, [("shots".to_string(), "Shots".to_string())]);
    assert!(
        gathered.unrepaired.is_empty(),
        "its look found nothing blocking"
    );
    let refused: Vec<&str> = gathered.refused.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(refused, ["broken", "cut"]);
    assert!(
        gathered.refused[0]
            .1
            .starts_with("its spec doesn't check: ")
    );
    assert_eq!(gathered.outside.len(), 1);
    assert_eq!(gathered.outside[0].0, "locked");
    assert_eq!(
        gathered.covers,
        BTreeMap::from([
            ("broken".to_string(), vec!["never".to_string()]),
            ("shots".to_string(), vec!["frame-shot".to_string()]),
        ])
    );
    assert_eq!(
        gathered.polish["shots"],
        ["`main`: Say Shots, not Items. Fix: Fix it."]
    );
    // The jobs keep which panel covers which.
    let jobs = unit.rig.store.inner.load_jobs().unwrap().unwrap();
    assert_eq!(jobs.covers, gathered.covers);
    // What may not land went back.
    assert_eq!(
        gathered.reverted,
        [
            changed("broken"),
            changed("cut"),
            changed("gone"),
            changed("locked")
        ]
    );
    gathered.report(&mut result);
    let summary = &result.summary;
    for line in [
        "Added Shots.",
        &format!("{LEFT_OUT}\n- shots: type: the shot kind has no type field"),
        &format!("{POLISH}\n- shots: `main`: Say Shots, not Items. Fix: Fix it."),
        &format!("{FIX_THEM}\n- broken: refused: its spec doesn't check: "),
        "- cut: refused: ",
        &format!("- later: {RAN_OUT}"),
        &format!("{OUTSIDE}\n- locked: it is an existing panel"),
        REVERTED,
        "The panel added is ready to use. 3 planned panels were not added.",
    ] {
        assert!(summary.contains(line), "{line:?} in {summary}");
    }
    // What PolyWright added wins over the designer saying it failed.
    assert!(!summary.contains("it did not finish"), "{summary}");
    // How it went is PolyWright's to say, never the designer's notes.
    assert!(!summary.contains("The shots fill in"), "{summary}");
}

#[test]
fn the_status_line_says_which_panels_still_need_their_look_s_changes() {
    let report = |added: &[&str], unrepaired: &[&str], failed: usize| {
        let gathered = Gathered {
            added: added
                .iter()
                .map(|id| (id.to_string(), id.to_uppercase()))
                .collect(),
            unrepaired: unrepaired
                .iter()
                .map(|id| {
                    (
                        id.to_string(),
                        vec!["empty: `map` shows nothing".to_string()],
                    )
                })
                .collect(),
            refused: (0..failed)
                .map(|at| (format!("gone-{at}"), "it broke".to_string()))
                .collect(),
            ..Gathered::default()
        };
        let mut result = TaskResult {
            summary: serde_json::json!({"panels": [], "failed": [], "notes": "All six panels are ready to use."})
                .to_string(),
            ..TaskResult::default()
        };
        gathered.report(&mut result);
        result.summary
    };
    let six = ["a", "b", "c", "d", "e", "level-maps"];
    let said = report(&six, &["level-maps"], 0);
    assert!(
        said.ends_with(
            "5 of the 6 panels added are ready to use; level-maps still needs the changes its \
             look asked for."
        ),
        "{said}"
    );
    assert!(!said.contains("All six"), "{said}");
    let said = report(&["a", "b"], &["a", "b"], 1);
    assert!(
        said.ends_with(
            "0 of the 2 panels added are ready to use; a and b still need the changes their \
             look asked for. 1 planned panel was not added."
        ),
        "{said}"
    );
    let said = report(&["a", "b"], &["a"], 0);
    assert!(
        said.contains("1 of the 2 panels added is ready to use"),
        "{said}"
    );
    assert!(report(&["a", "b"], &[], 0).ends_with("All 2 panels added are ready to use."));
    // One panel, and it is the one flagged: never "0 of the 1 panels".
    let said = report(&["a"], &["a"], 0);
    assert!(
        said.ends_with(
            "The panel added isn't ready to use: a still needs the changes its look asked for."
        ),
        "{said}"
    );
    // The magic-demo Gameplay panel: one panel unrepaired beside one no
    // look judged, and neither is counted as ready.
    let mixed = Gathered {
        added: ["a", "b", "c"]
            .iter()
            .map(|id| (id.to_string(), id.to_uppercase()))
            .collect(),
        unrepaired: BTreeMap::from([("a".to_string(), vec!["cut".to_string()])]),
        unlooked: BTreeMap::from([("b".to_string(), Unlooked::default())]),
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    mixed.report(&mut result);
    assert!(
        result.summary.ends_with(
            "1 of the 3 panels added is ready to use; a still needs the changes its look asked \
             for; b isn't known to be ready, not looked at after its last change."
        ),
        "{}",
        result.summary
    );
    assert!(report(&[], &[], 2).ends_with("No panels were added.\n\nNot added (ask the panel designer again for each):\n- gone-0: refused: it broke\n- gone-1: refused: it broke"));
}

#[test]
fn another_task_has_no_panels_and_a_designer_picked_up_has_its_scope() {
    let unit = unit();
    let work = tempfile::tempdir().unwrap();
    let coder = TaskRecord {
        specialist: "coder".to_string(),
        ..designer_task(work.path(), "shots")
    };
    assert_eq!(
        unit.service.gather_panels(&coder, None, &Ending::default()),
        None
    );
    // Untracked, read with no workspace and an answer that isn't JSON.
    let record = designer_task(work.path(), "shots");
    put(work.path(), "shots", &shots_spec("shots"));
    let gathered = unit
        .service
        .gather_panels(&record, None, &Ending::default())
        .unwrap();
    assert!(gathered.added.is_empty());
    assert!(gathered.unfenced.is_some());
    let mut result = TaskResult {
        summary: "I made one.".to_string(),
        ..TaskResult::default()
    };
    gathered.report(&mut result);
    assert!(
        result
            .summary
            .starts_with("I made one.\n\nNo panels were added.")
    );
    assert!(result.notes[0].starts_with(UNFENCED), "{:?}", result.notes);
}

#[test]
fn a_panel_that_reads_wrong_says_why() {
    let unit = unit();
    let work = tempfile::tempdir().unwrap();
    assert!(unit.service.checked_panel(work.path(), "none").is_err());
    put(work.path(), "named", &shots_spec("other"));
    let why = unit
        .service
        .checked_panel(work.path(), "named")
        .unwrap_err();
    assert!(why.contains("named after its id"), "{why}");
    put(
        work.path(),
        "extra",
        &format!("{}bogus: 1\n", shots_spec("extra")),
    );
    let why = unit
        .service
        .checked_panel(work.path(), "extra")
        .unwrap_err();
    assert!(why.contains("bogus"), "{why}");
    let local = panel::panel_path(work.path(), PanelStorage::Local, "here");
    std::fs::create_dir_all(local.parent().unwrap()).unwrap();
    std::fs::write(local, shots_spec("here")).unwrap();
    assert_eq!(
        unit.service.checked_panel(work.path(), "here").unwrap(),
        "Shots"
    );
}

#[test]
fn a_panel_showing_a_page_that_is_nowhere_does_not_check_at_the_end_of_the_task() {
    let unit = unit();
    let work = tempfile::tempdir().unwrap();
    let web = "panel_id: canvas\ntitle: Canvas\nlayout: main\ncomponents:\n  - slot: main\n    component: view.web\n    props: { entry: web/canvas.html }\n";
    put(work.path(), "canvas", web);
    let why = unit
        .service
        .checked_panel(work.path(), "canvas")
        .unwrap_err();
    assert!(
        why.contains("no page named \"web/canvas.html\" is in the project"),
        "{why}"
    );
    // The page in the copy, or only in the project, is there.
    std::fs::create_dir_all(work.path().join("web")).unwrap();
    std::fs::write(work.path().join("web/canvas.html"), "<html></html>").unwrap();
    assert_eq!(
        unit.service.checked_panel(work.path(), "canvas").unwrap(),
        "Canvas"
    );
    std::fs::remove_dir_all(work.path().join("web")).unwrap();
    let root = &unit.service.project.root;
    std::fs::create_dir_all(root.join("web")).unwrap();
    std::fs::write(root.join("web/canvas.html"), "<html></html>").unwrap();
    assert_eq!(
        unit.service.checked_panel(work.path(), "canvas").unwrap(),
        "Canvas"
    );
}

#[test]
fn a_designer_that_failed_after_adding_panels_succeeded_with_them() {
    let gathered = Gathered {
        added: vec![("shots".to_string(), "Shots".to_string())],
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    let failed = TaskStatus::Failed {
        message: "out of turns".to_string(),
    };
    assert_eq!(
        gathered.outcome(failed.clone(), &mut result),
        TaskStatus::Succeeded
    );
    assert_eq!(result.notes, [format!("{RUN_ENDED_EARLY}out of turns")]);
    let none = Gathered::default();
    assert_eq!(none.outcome(failed.clone(), &mut result), failed);
    assert_eq!(
        gathered.outcome(TaskStatus::Cancelled, &mut result),
        TaskStatus::Cancelled
    );
}

#[test]
fn a_summary_says_what_was_kept_out_and_names_in_a_sentence() {
    let gathered = Gathered {
        kept_out: vec!["src/app.js".to_string()],
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    gathered.report(&mut result);
    assert!(
        result
            .summary
            .contains(&format!("Kept out: src/app.js. {KEPT_OUT}")),
        "{}",
        result.summary
    );
    assert_eq!(join(&[]), "");
    assert_eq!(join(&["A"]), "A");
    assert_eq!(join(&["A", "B", "C"]), "A, B and C");
}

#[test]
fn a_panel_submitted_without_the_repairs_its_look_asked_for_is_flagged() {
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_d".to_string())).unwrap().dir;
    let record = designer_task(&work, "shots, cards");
    let text = shots_spec("shots");
    put(&work, "shots", &text);
    put(&work, "cards", &shots_spec("cards"));
    let repair = |hash: String| LookVerdict {
        hash,
        judged: Judged::Repair,
        problems: vec![found("The title is cut off.")],
        polish: Vec::new(),
        summary: "Cut off.".to_string(),
        round: 1,
        repairing: Vec::new(),
        brief: String::new(),
    };
    // The shots were submitted as judged; the cards were written again
    // and their second look found the problem gone.
    write_verdict(&work, "shots", &repair(crate::look_desk::panel_hash(&text)));
    let mut fixed = repair("the cards as written again".to_string());
    fixed.repairing = std::mem::take(&mut fixed.problems);
    (fixed.judged, fixed.round) = (Judged::Good, 2);
    write_verdict(&work, "cards", &fixed);
    let changed = |id: &str| Landed::Added(format!(".polywright/panels/{id}.yaml"));
    lander.set_changes(&record.id, vec![changed("shots"), changed("cards")]);
    let mut result = TaskResult::default();
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert_eq!(gathered.added.len(), 2, "both work, so both are added");
    assert_eq!(
        gathered.unrepaired,
        BTreeMap::from([(
            "shots".to_string(),
            vec!["`main`: The title is cut off. Fix: Fix it.".to_string()]
        )])
    );
    gathered.report(&mut result);
    let flagged = format!("{UNREPAIRED}\n- shots: `main`: The title is cut off. Fix: Fix it.");
    assert!(result.summary.contains(&flagged), "{}", result.summary);
}

#[test]
fn a_panel_written_again_after_its_last_look_is_not_called_unrepaired() {
    // Live run 9: the designer's last write fixed what its looks found,
    // after they ran out; the summary called the panels unrepaired.
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_d".to_string())).unwrap().dir;
    let record = designer_task(&work, "shots, cards");
    put(&work, "shots", &shots_spec("shots"));
    put(&work, "cards", &shots_spec("cards"));
    let problem = found("The title is cut off.");
    // The shots' third and last look found the problem left, on an earlier
    // write; the cards' look after their repair couldn't judge them.
    let left = LookVerdict {
        hash: "the shots as looked at".to_string(),
        judged: Judged::Repair,
        problems: vec![problem.clone()],
        polish: Vec::new(),
        summary: "Cut off.".to_string(),
        round: 3,
        repairing: vec![problem.clone()],
        brief: String::new(),
    };
    write_verdict(&work, "shots", &left);
    let unjudged = LookVerdict::unjudged(
        &crate::look_desk::panel_hash(&shots_spec("cards")),
        "no answer",
    );
    let unjudged = LookVerdict {
        repairing: vec![problem.clone()],
        round: 2,
        ..unjudged
    };
    write_verdict(&work, "cards", &unjudged);
    let changed = |id: &str| Landed::Added(format!(".polywright/panels/{id}.yaml"));
    lander.set_changes(&record.id, vec![changed("shots"), changed("cards")]);
    let mut result = TaskResult::default();
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert_eq!(gathered.added.len(), 2);
    assert!(gathered.unrepaired.is_empty(), "{:?}", gathered.unrepaired);
    // Each says why no look judged it: no look was owed when it landed.
    let cards_why = "Its last look couldn't judge it: no answer.".to_string();
    let shots_why = crate::look_desk::LOOKS_SPENT.to_string();
    let unlooked = |why: &str| Unlooked {
        why: why.to_string(),
        found: vec![problem.said()],
    };
    assert_eq!(
        gathered.unlooked,
        BTreeMap::from([
            ("cards".to_string(), unlooked(&cards_why)),
            ("shots".to_string(), unlooked(&shots_why)),
        ])
    );
    assert_eq!(unit.rig.reasoner.requests().len(), 0, "no look was taken");
    gathered.report(&mut result);
    let summary = &result.summary;
    assert!(!summary.contains(UNREPAIRED), "{summary}");
    // One such panel, alone.
    let one = Gathered {
        added: vec![("shots".to_string(), "Shots".to_string())],
        unlooked: BTreeMap::from([("shots".to_string(), unlooked(&shots_why))]),
        ..Gathered::default()
    };
    let mut alone = TaskResult::default();
    one.report(&mut alone);
    assert!(
        alone.summary.ends_with(
            "The panel added isn't ready to use: shots isn't known to be ready, not looked at \
             after its last change."
        ),
        "{}",
        alone.summary
    );
    for line in [
        // Why first, then what an earlier look found, under it.
        format!(
            "{UNLOOKED}\n- cards: {cards_why}\n  - {said}\n- shots: {shots_why}\n  - {said}",
            said = problem.said()
        ),
        "0 of the 2 panels added are ready to use; cards and shots aren't known to be ready, \
         not looked at after their last change."
            .to_string(),
    ] {
        assert!(summary.contains(&line), "{line:?} in {summary}");
    }
}

#[test]
fn a_designer_whose_reported_panels_never_landed_fails_saying_what_is_missing() {
    // Live run 17: the writer's every write was refused, it submitted the
    // panel anyway, and the summary named it as written.
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_e".to_string())).unwrap().dir;
    let record = designer_task(&work, "levels");
    let designed = PanelsDesigned {
        panels: vec![PanelNamed {
            id: "levels".to_string(),
            title: "Levels".to_string(),
            jobs: Vec::new(),
        }],
        failed: vec![PanelFailed {
            id: "levels".to_string(),
            why: "said twice".to_string(),
        }],
        notes: String::new(),
        left_out: Vec::new(),
    };
    let mut result = TaskResult {
        summary: serde_json::to_string(&designed).unwrap(),
        ..TaskResult::default()
    };
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert!(gathered.added.is_empty());
    assert_eq!(
        gathered.unlanded,
        [("levels".to_string(), "said twice".to_string())]
    );
    gathered.report(&mut result);
    assert!(
        result
            .summary
            .contains(&format!("{FIX_THEM}\n- levels: said twice")),
        "{}",
        result.summary
    );
    // Never a success with nothing in it: it fails, saying what and why.
    let status = gathered.outcome(TaskStatus::Succeeded, &mut result);
    assert_eq!(
        status,
        TaskStatus::Failed {
            message: format!("{NONE_ADDED} levels (said twice)."),
        }
    );
    // One only reported written is missing for want of any write.
    let claimed = PanelsDesigned {
        failed: Vec::new(),
        ..designed
    };
    let never = |_: &str| false;
    let (unlanded_, unchanged) = unlanded(&Gathered::default(), &claimed, &never, None);
    assert_eq!(
        unlanded_,
        [("levels".to_string(), NEVER_WRITTEN.to_string())]
    );
    assert!(unchanged.is_empty());
    // Written this run as it already was: unchanged, not missing.
    let wrote = |id: &str| id == "levels";
    let (unlanded_, unchanged) = unlanded(&Gathered::default(), &claimed, &wrote, None);
    assert!(unlanded_.is_empty());
    assert_eq!(unchanged, ["levels"]);
    // The task's changes unread: that is why, not that nothing was written.
    let unread = Some(format!("{CHANGES_UNREAD}disk full"));
    let (unlanded_, _) = unlanded(&Gathered::default(), &claimed, &never, unread);
    assert_eq!(
        unlanded_,
        [("levels".to_string(), format!("{CHANGES_UNREAD}disk full"))]
    );
    // A designer that planned nothing and added nothing still succeeds.
    let nothing = Gathered::default();
    assert_eq!(
        nothing.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Succeeded
    );
}

#[test]
fn unchanged_panels_succeed_and_outside_ones_count_as_not_added() {
    // Every panel written as it was: it succeeds, saying so.
    let unchanged = Gathered {
        unchanged: vec!["shots".to_string()],
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    unchanged.report(&mut result);
    assert!(
        result.summary.contains(&format!("{UNCHANGED} shots.")),
        "{}",
        result.summary
    );
    assert_eq!(
        unchanged.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Succeeded
    );
    // Only panels outside the scope: nothing was added, and it says why.
    let outside = Gathered {
        outside: vec![("locked".to_string(), "it is an existing panel".to_string())],
        ..Gathered::default()
    };
    assert_eq!(
        outside.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Failed {
            message: format!(
                "{NONE_ADDED} locked (outside this run's scope: it is an existing panel)."
            ),
        }
    );
}

#[test]
fn a_plan_that_planned_nothing_fails_for_missing_kinds_and_succeeds_with_nothing_to_add() {
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_np".to_string())).unwrap().dir;
    let record = designer_task(&work, "levels");
    // What the plan stage noted with items__no_plan, read directly: the
    // summary stage only restates it.
    let staged = polywright_context::stage::StagedRun::new(&unit.rig.project.root, "task_d");
    std::fs::create_dir_all(staged.dir()).unwrap();
    let said = r#"{"missing_kinds": ["level", "tileset"], "why": "Levels need them."}"#;
    std::fs::write(staged.dir().join("no_plan.json"), said).unwrap();
    let gathered = unit
        .service
        .gather_panels(&record, None, &Ending::default())
        .unwrap();
    let mut result = TaskResult::default();
    gathered.report(&mut result);
    let failed = format!("{NEEDS_KINDS} the level and tileset kinds. Levels need them.");
    assert!(result.summary.starts_with(&failed), "{}", result.summary);
    assert_eq!(
        gathered.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Failed { message: failed }
    );
    // Nothing to add: a success that says so.
    let covered = Gathered {
        no_plan: Some(crate::context_mcp::NoPlan {
            unread: Vec::new(),
            missing_kinds: Vec::new(),
            why: "Sprites covers it.".to_string(),
        }),
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    covered.report(&mut result);
    assert!(
        result
            .summary
            .starts_with(&format!("{NOTHING_TO_ADD} Sprites covers it.")),
        "{}",
        result.summary
    );
    assert_eq!(
        covered.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Succeeded
    );
    let one = crate::context_mcp::NoPlan {
        unread: Vec::new(),
        missing_kinds: vec!["level".to_string()],
        why: "x".to_string(),
    };
    assert_eq!(
        needs_kinds(&one).unwrap(),
        format!("{NEEDS_KINDS} the level kind. x")
    );
}

pub(crate) fn entry(panel: Option<&str>, what: &str, why: &str) -> LeftOut {
    LeftOut::Entry {
        panel: panel.map(str::to_string),
        what: what.to_string(),
        why: why.to_string(),
    }
}

/// The summary `gathered` and `said` (the designer's own `left_out`) make.
fn summarized(gathered: &Gathered, said: Vec<LeftOut>) -> String {
    let designed = PanelsDesigned {
        left_out: said,
        ..PanelsDesigned::default()
    };
    let mut result = TaskResult {
        summary: serde_json::to_string(&designed).unwrap(),
        ..TaskResult::default()
    };
    gathered.report(&mut result);
    result.summary
}

#[test]
fn what_the_writers_kept_as_left_out_is_said_once_with_what_the_summary_adds() {
    let gathered = Gathered {
        left_out: vec![entry(
            Some("shots"),
            "type",
            "the shot kind has no type field",
        )],
        ..Gathered::default()
    };
    let summary = summarized(
        &gathered,
        vec![
            entry(Some("shots"), "a type column", "no type field"),
            entry(None, "size filter", "no item has a size"),
        ],
    );
    assert!(
        summary.contains(&format!(
            "{LEFT_OUT}\n- shots: type: the shot kind has no type field\n- size filter: no item \
             has a size"
        )),
        "{summary}"
    );
    // Without the summary's answer, what the writers kept is still said.
    let mut bare = TaskResult::default();
    gathered.report(&mut bare);
    assert!(bare.summary.contains("- shots: type: the shot"), "{bare:?}");
}

#[test]
fn a_plan_that_hands_the_request_on_for_kinds_leaves_nothing_out() {
    // Live run B2's summary listed "the model-designer approval flow was
    // not started", false a moment later: the request goes on through the
    // model designer, so nothing of it is left out.
    let said = vec![
        entry(Some("enemies"), "Enemies panel", "no plan was written"),
        entry(
            None,
            "enemy kind",
            "the model-designer approval flow was not started",
        ),
    ];
    let no_plan = Some(crate::context_mcp::NoPlan {
        unread: Vec::new(),
        missing_kinds: vec!["enemy".to_string()],
        why: "No enemy kind.".to_string(),
    });
    // What a writer kept is said even so.
    let kept = entry(Some("bosses"), "phase", "no phase field");
    let handed_on = Gathered {
        no_plan: no_plan.clone(),
        handed_on: true,
        left_out: vec![kept.clone()],
        ..Gathered::default()
    };
    let summary = summarized(&handed_on, said.clone());
    assert!(
        summary.starts_with(&format!("{NEEDS_KINDS} the enemy kind.")),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("{LEFT_OUT}\n- bosses: phase: no phase field")),
        "{summary}"
    );
    assert!(!summary.contains("approval flow"), "{summary}");
    // Kinds missing, but the request not handed on (not the Project
    // Agent's dispatch, say): every line is said.
    let kept_here = Gathered {
        no_plan,
        ..Gathered::default()
    };
    assert!(summarized(&kept_here, said.clone()).contains("approval flow"));
    // Nothing to add, what it says it left out is still said.
    let covered = Gathered {
        no_plan: Some(crate::context_mcp::NoPlan {
            unread: Vec::new(),
            missing_kinds: Vec::new(),
            why: "Enemies covers it.".to_string(),
        }),
        ..Gathered::default()
    };
    assert!(summarized(&covered, said).contains(LEFT_OUT));
    // Kinds named in words that read as no id still fail as missing kinds,
    // in the plan's own words.
    let unread = crate::context_mcp::NoPlan {
        unread: vec!["3d model".to_string()],
        missing_kinds: Vec::new(),
        why: "x".to_string(),
    };
    assert_eq!(
        needs_kinds(&unread).unwrap(),
        format!("{NEEDS_KINDS} the \"3d model\" kind. x")
    );
}

#[test]
fn a_thing_left_out_is_said_once_and_polish_keeps_every_note() {
    // A Files panel asked for name, size and owner: the `file` kind has no
    // owner, and the item-board parts were dropped.
    let gathered = Gathered {
        left_out: vec![
            entry(Some("files"), "owner", "the file kind has no owner field"),
            entry(Some("files"), "field_grid", "not used here"),
            entry(Some("files"), "create", "not used here"),
            entry(Some("files"), "select", "not used here"),
        ],
        polish: BTreeMap::from([(
            "files".to_string(),
            vec![
                "Size values are shown without a unit.".to_string(),
                "The size column lacks a heading.".to_string(),
            ],
        )]),
        ..Gathered::default()
    };
    let summary = summarized(
        &gathered,
        vec![
            entry(None, "Owner column", "owner is unavailable"),
            entry(Some("files"), "owner", "no owner field"),
            entry(Some("files"), "field_grid", "dropped"),
            entry(None, "create", "dropped"),
            entry(None, "", "nothing"),
            LeftOut::Plain("files:".to_string()),
            LeftOut::Plain("  ".to_string()),
        ],
    );
    for thing in ["owner", "field_grid", "create", "select"] {
        let bullet = format!("- files: {thing}:");
        assert_eq!(summary.matches(&bullet).count(), 1, "{thing}: {summary}");
    }
    assert!(!summary.contains("unavailable"), "{summary}");
    // No bullet that says nothing.
    assert!(!summary.contains("- files:\n") && !summary.ends_with("- files:"));
    assert!(!summary.contains("- \n"), "{summary}");
    // Every polish note stays, even one that says "without" or "lacks".
    assert!(summary.contains("- files: Size values are shown without a unit."));
    assert!(summary.contains("- files: The size column lacks a heading."));
}

#[test]
fn a_summary_entry_is_dropped_only_for_the_same_panel_and_thing() {
    // One kept summary entry never hides a later one of the same panel.
    let said = merge(
        &[],
        &[
            entry(Some("files"), "sort by date", "x"),
            entry(Some("files"), "export button", "y"),
            entry(Some("files"), "Sort by date", "again"),
            entry(None, "export button", "no panel"),
        ],
    );
    assert_eq!(said, ["files: sort by date: x", "files: export button: y"]);
    // Two panels leaving out the same thing, or two part statuses, are
    // each said, and nothing a writer recorded is dropped.
    let recorded = [
        entry(Some("files"), "owner column", "a"),
        entry(Some("tasks"), "owner column", "b"),
        entry(Some("files"), "part_status:music", "c"),
        entry(Some("files"), "part_status:sound", "d"),
        entry(Some("files"), "owner column", "a"),
        entry(None, "", ""),
    ];
    assert_eq!(merge(&recorded, &[]).len(), 5);
    // A summary entry for a panel not recorded is added.
    let said = merge(&recorded, &[entry(Some("shots"), "owner", "z")]);
    assert_eq!(said.len(), 6);
    // A thing named but with no panel is the recorded one, for any panel.
    assert_eq!(merge(&recorded, &[entry(None, "Owner", "z")]).len(), 5);
    // Another thing that only mentions a recorded word is its own thing.
    let recorded = [entry(Some("files"), "size", "no size")];
    let said = merge(
        &recorded,
        &[entry(None, "a chart of file size distribution", "q")],
    );
    assert_eq!(said.len(), 2, "{said:?}");
}

#[test]
fn a_plain_line_is_shown_as_it_is_and_dropped_only_when_exactly_repeated() {
    let recorded = [LeftOut::Plain(" files: a type column ".to_string())];
    let summary = [
        LeftOut::Plain("files: a type column".to_string()),
        LeftOut::Plain("a type column:".to_string()),
        LeftOut::Plain("files:".to_string()),
        LeftOut::Plain("owner column, too".to_string()),
        entry(None, "owner", "no field"),
    ];
    assert_eq!(
        merge(&recorded, &summary),
        [
            "files: a type column",
            "a type column:",
            "owner column, too",
            "owner: no field"
        ]
    );
    // An entry without a why or a panel is its name alone.
    assert_eq!(merge(&[entry(Some(" "), "owner", "")], &[]), ["owner"]);
}

/// What `recorded` and `summary` say left out, with no panel titles at
/// hand.
fn merge(recorded: &[LeftOut], summary: &[LeftOut]) -> Vec<String> {
    left_out::merge(recorded, summary, &[])
}

/// An entry from a `panel: what: why` line as live run 6 of 2026-11-11
/// printed it.
fn printed(line: &str) -> LeftOut {
    let mut parts = line.splitn(3, ": ");
    let panel = parts.next().unwrap();
    let what = parts.next().unwrap();
    entry(Some(panel), what, parts.next().unwrap())
}

/// The 19 things live run 6's writers recorded on the desk, one per line.
const LIVE_RECORDED: [&str; 19] = [
    "audio: Recompose: No agent named composer exists in the project (available: coder, investigator, scaffolder, panel_designer), so the ctl.invoke button was rejected.",
    "audio: Regenerate: No agent named sound-designer exists, and no sound-effect generation model is connected, so generation waits.",
    "audio: agent_status:composer: agent/composer is not an item in the project.",
    "audio: agent_status:sound-designer: agent/sound-designer is not an item in the project.",
    "cast: ctl.invoke Redraw (character and monster): The sprite-artist agent does not exist yet (only coder, investigator, scaffolder and panel_designer do), so the check rejects the buttons.",
    "cast: view.agent_status sprite-artist: There is no agent/sprite-artist item to bind to yet.",
    "cast: table inline editing: ctl.field_edit does not apply to view.table, so the monster values are edited in the field_grid beside the sprite.",
    "levels: ctl.invoke:level-designer: No level-designer agent exists (only coder, investigator, scaffolder, panel_designer), so the Lay out / Regenerate button can't be added.",
    "levels: view.agent_status:level-designer: There is no level-designer agent item to bind to.",
    "spells-and-tiles: invoke sprite-artist (effect, icon): no agent named sprite-artist exists; only coder, investigator, scaffolder and panel_designer do",
    "spells-and-tiles: invoke tile-artist Regenerate: no agent named tile-artist exists in the project",
    "spells-and-tiles: agent_status tile-artist: there is no agent/tile-artist item to bind to",
    "story: ctl.text_edit on script: ctl.text_edit does not accept a markdown asset binding (needs a document or record), so the script is shown read-only.",
    "story: graph of chapter+level+character+music: view.graph binds one kind per component; I used separate chapter and level graphs (levels link to chapters and music); character is not shown.",
    "story: ctl.field_edit on collection table: ctl.field_edit does not apply to view.table; members are edited in a field_grid beside it.",
    "story: ctl.invoke Project Agent: No agent item exists; drafts come from the Project Agent conversation.",
    "workshop: agent_status:game-coder: No agent items exist in the project (only coder, investigator, scaffolder and panel_designer are known to the invoke check), so there is nothing to bind a status view to.",
    "workshop: agent definition text_edit: Agent items are locked and refuse ctl.text_edit, and the toml definition part cannot be bound to text_doc, so the Agents tab shows the agent's fields read-only.",
    "workshop: invoke:game-coder: There is no agent named game-coder; the request button uses the available coder agent on the Project Agent conversation.",
];

/// The 16 of them live run 6's summary stage said again, in other words.
const LIVE_RESTATED: [&str; 16] = [
    "story: ctl.text_edit:script: ctl.text_edit does not accept a markdown asset binding, so the chapter script is shown read-only.",
    "story: graph:character: view.graph binds one kind per component, so the chapter and level graphs were built and character is not shown.",
    "story: ctl.field_edit:collection table: ctl.field_edit does not apply to a table; collection members are edited in a field grid beside it.",
    "story: ctl.invoke:Project Agent: No agent item exists; chapters are drafted by the Project Agent in conversation.",
    "cast: ctl.invoke:Redraw (character and monster): The sprite-artist agent does not exist in the project yet, so the Redraw buttons were rejected.",
    "cast: view.agent_status:sprite-artist: There is no agent/sprite-artist item to bind to yet.",
    "spells-and-tiles: ctl.invoke:sprite-artist (effect, icon): The sprite-artist agent does not exist in the project yet, so these Redraw buttons were rejected.",
    "spells-and-tiles: ctl.invoke:tile-artist Regenerate: The tile-artist agent does not exist in the project yet.",
    "spells-and-tiles: view.agent_status:tile-artist: There is no agent/tile-artist item to bind to.",
    "audio: ctl.invoke:composer (Recompose): The composer agent does not exist in the project yet, so the button was rejected.",
    "audio: ctl.invoke:sound-designer (Regenerate): The sound-designer agent does not exist and no sound-effect model is connected, so generation waits.",
    "audio: view.agent_status:composer: agent/composer is not an item in the project yet.",
    "audio: view.agent_status:sound-designer: agent/sound-designer is not an item in the project yet.",
    "workshop: view.agent_status:game-coder: No game-coder agent item exists, so there is nothing to bind a status view to.",
    "workshop: ctl.text_edit:agent definition: Agent items are locked and the TOML definition part cannot be bound to a text document, so the Agents tab shows the definition read-only.",
    "workshop: ctl.invoke:game-coder: No game-coder agent exists, so the request button was not added; feature requests go through the Project Agent conversation for now.",
];

#[test]
fn live_run_6_says_each_thing_its_writers_left_out_once() {
    // Issue #212: the summary stage reworded 16 of the writers' 19
    // entries, and both copies were printed, 35 lines for 19 things: the
    // rewording made each a thing of its own.
    let recorded: Vec<LeftOut> = LIVE_RECORDED.iter().map(|line| printed(line)).collect();
    let restated: Vec<LeftOut> = LIVE_RESTATED.iter().map(|line| printed(line)).collect();
    assert_eq!(
        merge(&recorded, &[]).len() + merge(&[], &restated).len(),
        35
    );
    let gathered = Gathered {
        left_out: recorded,
        ..Gathered::default()
    };
    let summary = summarized(&gathered, restated);
    let lines: Vec<String> = LIVE_RECORDED
        .iter()
        .map(|line| format!("- {line}"))
        .collect();
    assert!(
        summary.contains(&format!("{LEFT_OUT}\n{}", lines.join("\n"))),
        "{summary}"
    );
    assert_eq!(summary.matches("\n- ").count(), 19, "{summary}");
}

#[test]
fn a_summary_entry_is_not_said_of_a_panel_its_writer_kept_records_for() {
    // The writer of `files` wrote it; the writer of `maps` answered
    // written false; both kept what they leave out. `maps` was kept by a
    // plain line, which the desk starts with its id.
    let recorded = [
        entry(Some("files"), "owner", "no owner field"),
        LeftOut::Plain("maps: no tile layer to draw".to_string()),
    ];
    let gathered = Gathered {
        added: vec![("files".to_string(), "Files".to_string())],
        left_out: recorded.to_vec(),
        ..Gathered::default()
    };
    let summary = summarized(
        &gathered,
        vec![
            // Of a panel with records, written or not: not said, by id in
            // any case or spacing.
            entry(Some("files"), "an owner column", "reworded"),
            entry(Some(" Maps "), "map view", "the maps panel was not written"),
            // Of a panel written whose writer kept nothing, or one that
            // failed with none: said, as nothing of it can be restated.
            entry(Some("tasks"), "due date", "the plan dropped it"),
            entry(Some("sounds"), "waveform", "the sounds panel failed"),
            // Of no panel, such as a job no planned panel covers: said.
            entry(None, "a calendar", "no planned panel covers it"),
            LeftOut::Plain("files: a plain line".to_string()),
        ],
    );
    assert!(
        summary.contains(&format!(
            "{LEFT_OUT}\n- files: owner: no owner field\n- maps: no tile layer to draw\n- tasks: \
             due date: the plan dropped it\n- sounds: waveform: the sounds panel failed\n- a \
             calendar: no planned panel covers it\n- files: a plain line"
        )),
        "{summary}"
    );
    assert!(!summary.contains("reworded") && !summary.contains("map view"));
    // A request handed on still says what the writers kept, and only that.
    let handed_on = Gathered {
        handed_on: true,
        ..gathered
    };
    let said = summarized(&handed_on, vec![entry(None, "a calendar", "x")]);
    assert!(
        said.contains(&format!(
            "{LEFT_OUT}\n- files: owner: no owner field\n- maps: no tile layer to draw"
        )),
        "{said}"
    );
    assert!(!said.contains("calendar"), "{said}");
}

#[test]
fn a_summary_entry_naming_a_panel_by_its_title_finds_its_id() {
    let recorded = [
        entry(Some("audio"), "Recompose", "no composer agent"),
        // Records that name no panel id leave every panel open.
        entry(None, "a loose thing", "x"),
        LeftOut::Plain("no id here".to_string()),
        LeftOut::Plain("Not An Id: y".to_string()),
    ];
    let titles = [("audio", "Music and Sound"), ("cast", "Characters")];
    let said = left_out::merge(
        &recorded,
        &[
            // The title, folded as a thing's name is: not said.
            entry(Some("the music and sound"), "Regenerate", "reworded"),
            // A title whose panel has no records, or no title at all: said.
            entry(Some("Characters"), "portrait", "z"),
            entry(Some("Music"), "volume", "w"),
            entry(Some("a"), "loop", "v"),
        ],
        &titles,
    );
    assert_eq!(
        said,
        [
            "audio: Recompose: no composer agent",
            "a loose thing: x",
            "no id here",
            "Not An Id: y",
            "Characters: portrait: z",
            "Music: volume: w",
            "a: loop: v",
        ]
    );
    // Titles come from the panels added and those the summary named.
    let gathered = Gathered {
        added: vec![("cast".to_string(), "Characters".to_string())],
        left_out: vec![
            entry(Some("cast"), "role", "no role field"),
            entry(Some("story"), "script", "read-only"),
        ],
        ..Gathered::default()
    };
    let designed = PanelsDesigned {
        panels: vec![PanelNamed {
            id: "story".to_string(),
            title: "Story".to_string(),
            jobs: Vec::new(),
        }],
        left_out: vec![
            entry(Some("characters"), "a role column", "reworded"),
            entry(Some("Story"), "script editing", "reworded"),
        ],
        ..PanelsDesigned::default()
    };
    let mut result = TaskResult {
        summary: serde_json::to_string(&designed).unwrap(),
        ..TaskResult::default()
    };
    gathered.report(&mut result);
    assert!(!result.summary.contains("reworded"), "{}", result.summary);
}
