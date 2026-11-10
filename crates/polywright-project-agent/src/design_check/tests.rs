//! Checking each design the agent creator submits, while its run goes on.

use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use serde_json::json;

use super::*;
use crate::tests::routing::{creating, draft};
use crate::tests::support::*;

fn asked() -> DesignAsk {
    let args = serde_json::from_value(creating(true, Vec::new())).unwrap();
    DesignAsk {
        args,
        id: None,
        said: "Check my meshes".to_owned(),
        call: "call_1".to_owned(),
    }
}

impl Service {
    /// The verdict on `submission`, as Leviath reads it.
    fn check_design(&self, asked: &DesignAsk, submission: &str) -> Value {
        match self.checked_design(asked, submission) {
            Ok(()) => passed(),
            Err(problems) => refused(&problems),
        }
    }
}

fn validated(rig: &Rig) -> usize {
    let calls = rig.backend.calls().into_iter();
    calls
        .filter(|call| matches!(call, FakeBackendCall::ValidateGraph(_)))
        .count()
}

#[test]
fn a_design_polywright_can_use_passes_after_leviath_validated_it() {
    let unit = Rig::new(Vec::new()).unit();
    let verdict = unit
        .service
        .check_design(&asked(), &draft("mesh-checker", true, &["read_file"]));
    assert_eq!(verdict, json!({"ok": true}));
    assert_eq!(validated(&unit.rig), 1);
}

#[test]
fn what_leviath_or_polywright_finds_wrong_is_refused_with_every_problem() {
    let unit = Rig::new(Vec::new()).unit();
    let issue = "source.graph: edges[2].gate.require_regions[0]: no region named \"brief\"";
    unit.rig
        .backend
        .inner
        .on_validate_graph(Ok(vec![issue.to_string()]));
    let verdict = unit
        .service
        .check_design(&asked(), &draft("mesh-checker", true, &["read_file"]));
    assert_eq!(verdict["ok"], false);
    let reason = verdict["reason"].as_str().unwrap();
    assert!(reason.starts_with(REFUSED), "{reason}");
    assert!(reason.contains(&format!("- {issue}")), "{reason}");
    // One asked to only read that can write is refused for it too.
    let verdict = unit
        .service
        .check_design(&asked(), &draft("mesh-checker", false, &["write_file"]));
    let reason = verdict["reason"].as_str().unwrap();
    assert!(reason.contains("asked to only read"), "{reason}");
}

#[test]
fn an_answer_that_is_not_a_definition_or_has_a_bad_id_is_refused_without_the_retry_advice() {
    let unit = Rig::new(Vec::new()).unit();
    let verdict = unit.service.check_design(&asked(), "{\"id\": 3}");
    let reason = verdict["reason"].as_str().unwrap();
    assert!(
        reason.contains("is not a specialist definition"),
        "{reason}"
    );
    let verdict = unit
        .service
        .check_design(&asked(), &draft("Coder!", true, &["read_file"]));
    let reason = verdict["reason"].as_str().unwrap();
    assert!(reason.contains("is not kebab-case"), "{reason}");
    assert!(!reason.contains(RETRY), "{reason}");
    assert_eq!(validated(&unit.rig), 0);
}

#[test]
fn only_one_whole_definition_passes_and_anything_around_it_is_refused() {
    let unit = Rig::new(Vec::new()).unit();
    let design = draft("mesh-checker", true, &["read_file"]);
    // The live Audio Composer's submissions closed one brace too many;
    // others end with a code fence or a note. Leviath's schema refuses
    // them first; PolyWright never reads past them either.
    for after in ["}", "\n```", "\n\nNote: the brief stage reads the items."] {
        let verdict = unit
            .service
            .check_design(&asked(), &format!("{design}{after}"));
        assert_eq!(verdict["ok"], false, "{after:?}");
    }
    assert_eq!(
        unit.service
            .check_design(&asked(), &format!("  {design}\n")),
        json!({"ok": true})
    );
    let asked = asked();
    let drafted = unit.service.drafted(
        &asked.args,
        None,
        &format!("{design}}}"),
        crate::designing::By::Creator(&asked.said),
    );
    assert!(drafted.is_err());
    // A field the schema doesn't have is refused, never dropped.
    let mut extra: Value = serde_json::from_str(&design).unwrap();
    extra["notes"] = json!("more");
    let verdict = unit.service.check_design(&asked, &extra.to_string());
    assert_eq!(verdict["ok"], false);
    // A value cut short is broken, whatever follows.
    let cut: String = design.chars().take(design.len() / 2).collect();
    let verdict = unit.service.check_design(&asked, &format!("{cut}\n```"));
    let reason = verdict["reason"].as_str().unwrap();
    assert!(
        reason.contains("is not a specialist definition"),
        "{reason}"
    );
}

#[test]
fn only_the_user_s_own_words_ask_for_a_model_never_the_request_s_purpose() {
    // Live run 10: the Project Creator's reason for the Composer named
    // lyria-3-clip-preview, and the design kept it "because you asked for
    // it". The user never named a model.
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .backend
        .inner
        .on_models(Ok(vec![crate::tests::kinds::muse()]));
    let mut design: serde_json::Value =
        serde_json::from_str(&draft("mesh-checker", true, &["read_file"])).unwrap();
    let stage = &mut design["graph"]["stages"][0];
    stage["model"] = json!({"models": [{"model": "muse-spark-1.3"}, {"model": "gpt-5.5"}]});
    stage
        .as_object_mut()
        .map(|stage| stage.remove("model_role"));
    let design = design.to_string();
    let mut asked = asked();
    asked.args.purpose = "Check the game's meshes for holes, on gpt-5.5".to_owned();
    // Not asked for, the list is no role's: the stage is given the role of
    // its first model, and the design says so.
    let verdict = unit.service.check_design(&asked, &design);
    assert_eq!(verdict, json!({"ok": true}));
    let drafted = unit
        .service
        .drafted(
            &asked.args,
            None,
            &design,
            crate::designing::By::Creator(&asked.said),
        )
        .map(Design::by_creator)
        .unwrap_or_else(|_| panic!("the design is read"));
    assert!(
        drafted.specialist.model_reason.ends_with(
            "PolyWright gave the inspect stage the defined role: it named muse-spark-1.3, \
             gpt-5.5 rather than a role."
        ),
        "{}",
        drafted.specialist.model_reason
    );
    // The user's own words do.
    asked.said = "Check my meshes, on GPT-5.5 please".to_owned();
    let verdict = unit.service.check_design(&asked, &design);
    assert_eq!(verdict, json!({"ok": true}));
    let drafted = unit
        .service
        .drafted(
            &asked.args,
            None,
            &design,
            crate::designing::By::Creator(&asked.said),
        )
        .map(Design::by_creator)
        .unwrap_or_else(|_| panic!("the design is read"));
    assert_eq!(
        drafted.specialist.model_reason,
        "PolyWright kept gpt-5.5 on the inspect stage: you asked for it."
    );
}

#[test]
fn a_design_that_cannot_be_checked_now_passes_for_the_check_after_the_run() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .backend
        .inner
        .on_validate_graph(Err(BackendError::Unavailable("down".to_string())));
    let verdict = unit
        .service
        .check_design(&asked(), &draft("mesh-checker", true, &["read_file"]));
    assert_eq!(verdict, json!({"ok": true}));
}

#[test]
fn each_check_on_the_desk_is_answered_and_the_fix_stage_s_refusals_stop_the_run() {
    use polywright_agents::model_tools::{
        DESIGN_REFUSAL, DESIGN_REFUSALS, DESIGN_STAGE, PART_ARG, REFUSAL_REGIONS,
    };
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let folder = desk.dir.join(model_tools::DESIGNS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let ask = |id: &str, stage: &str, submission: &str| {
        let request = json!({"submission": submission, "stage": stage}).to_string();
        std::fs::write(folder.join(format!("{id}.request.json")), request).unwrap();
    };
    let answer = |id: &str| -> Value {
        let text = std::fs::read_to_string(folder.join(format!("{id}.answer.json"))).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    // What the next stage reads, as Leviath's seed call reads it.
    let region = |name: &str| {
        let (text, error) = model_tools::design_refusal(&desk, &json!({ PART_ARG: name }));
        assert!(!error, "{DESIGN_REFUSAL}: {text}");
        text
    };
    let [design, problems] = REFUSAL_REGIONS;
    assert_eq!(region(design), "", "nothing refused yet");
    // The design stage's refusals never stop the run: Leviath moves it on
    // to the fix stage after its replies.
    ask("1", DESIGN_STAGE, "not json");
    ask("2", DESIGN_STAGE, "{\"id\": 3}");
    let asked = asked();
    let refusals = unit
        .service
        .answer_designs(&desk, Some(&asked), Refusals::default());
    let counted = |all, fixes, stopped| Refusals {
        all,
        fixes,
        stopped,
    };
    assert_eq!(refusals, counted(2, 0, false));
    assert_eq!(answer("1")["ok"], false);
    assert_eq!(answer("2")["ok"], false);
    assert_eq!(DESIGN_REFUSALS, 2);
    assert_eq!(MOST_REFUSALS, 4);
    assert_eq!(unit.service.refused_design(&asked.key()), None);
    // Its last refusal is kept whole for the fix stage: the design as it
    // was submitted, and every problem, a line each.
    assert_eq!(region(design), "{\"id\": 3}");
    assert!(region(problems).starts_with("- The answer is not a specialist definition"));
    // The fix stage gets its own refusals; its last stops the run.
    ask("3", FIX_STAGE, "still not json");
    let refusals = unit.service.answer_designs(&desk, Some(&asked), refusals);
    assert_eq!(refusals, counted(3, 1, false));
    assert_eq!(region(design), "still not json");
    assert_eq!(unit.service.refused_design(&asked.key()), None);
    ask("4", FIX_STAGE, "never json");
    let refusals = unit.service.answer_designs(&desk, Some(&asked), refusals);
    assert_eq!(refusals, counted(4, FIX_REFUSALS, true));
    // The most refusals are kept for the task's end, which fails with
    // them, saying the fix stage ran; no design passes unchecked.
    let said = unit.service.refused_design(&asked.key()).unwrap();
    assert!(
        said.starts_with(&format!(
            "{GAVE_UP} 4 times, the last {FIX_REFUSALS} after its fix stage, so PolyWright \
             stopped it. What was still wrong:\n- The answer is not a specialist definition"
        )),
        "{said}"
    );
    assert_eq!(unit.service.refused_design(&asked.key()), None, "said once");
    // The latest refusal is kept too, for a run that ends any other way.
    let last = unit.service.last_refusal(&asked.key()).unwrap();
    assert!(last.starts_with(LAST_REFUSED), "{last}");
    assert!(last.contains("is not a specialist definition"), "{last}");
    assert_eq!(unit.service.last_refusal(&asked.key()), None, "said once");
    // Answered checks are not asked again; past the most refusals, a
    // submission is still refused, and the run is not stopped again.
    ask("5", FIX_STAGE, "still not json");
    let refusals = unit.service.answer_designs(&desk, Some(&asked), refusals);
    assert_eq!(refusals, counted(5, FIX_REFUSALS + 1, true));
    assert_eq!(answer("5")["ok"], false);
    assert_eq!(unit.service.refused_design(&asked.key()), None);
    // A run that wasn't asked for a design has each submission pass, and
    // keeps nothing.
    ask("6", FIX_STAGE, "not json");
    let none = unit
        .service
        .answer_designs(&desk, None, Refusals::default());
    assert_eq!(none, Refusals::default());
    assert_eq!(answer("6"), json!({"ok": true}));
    assert_eq!(region(design), "still not json");
}

#[test]
fn a_refusal_the_desk_cannot_keep_is_still_answered() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let folder = desk.dir.join(model_tools::DESIGNS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    // Where the refusal is kept is a folder: it can't be written.
    std::fs::create_dir_all(desk.dir.join(model_tools::REFUSAL_FILE)).unwrap();
    let request = json!({"submission": "nope"}).to_string();
    std::fs::write(folder.join("1.request.json"), request).unwrap();
    let _trace = polywright_testkit::tracing_guard();
    let refusals = unit
        .service
        .answer_designs(&desk, Some(&asked()), Refusals::default());
    assert_eq!(refusals.all, 1);
    let text = std::fs::read_to_string(folder.join("1.answer.json")).unwrap();
    let verdict: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(verdict["ok"], false);
}

#[test]
fn the_desk_watcher_answers_design_checks_for_the_run_it_was_given() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .model_desk_poll_ms
        .store(5, std::sync::atomic::Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let folder = desk.dir.join(model_tools::DESIGNS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let request = json!({"submission": "nope"}).to_string();
    std::fs::write(folder.join("1.request.json"), request).unwrap();
    let id = polywright_core::ConversationId("c1".to_string());
    unit.service
        .watch_model_desk(desk.clone(), id, Some(asked()));
    polywright_testkit::wait_until("the check's answer", &mut || {
        folder.join("1.answer.json").exists()
    });
    let text = std::fs::read_to_string(folder.join("1.answer.json")).unwrap();
    let verdict: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(verdict["ok"], false);
}

#[test]
fn a_design_making_two_kinds_one_after_another_branches_by_the_task() {
    // Live run 6: the Sprite Artist's brief led to the character sheets,
    // which led to the tiles, so a tile set's task drew a character sheet.
    let rig = Rig::new(Vec::new());
    for kind in crate::pieces::tests::hop_kinds() {
        use polywright_context::testing::Seed as _;
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let unit = rig.unit();
    let agent = crate::pieces::tests::sprite_artist();
    let design = json!({
        "id": agent.id,
        "name": agent.name,
        "description": agent.description,
        "read_only": false,
        "produces": agent.produces,
        "stages": agent.stages,
        "graph": agent.graph,
    });
    let asked = asked();
    let drafted = unit
        .service
        .drafted(
            &asked.args,
            None,
            &design.to_string(),
            crate::designing::By::Creator(&asked.said),
        )
        .unwrap_or_else(|_| panic!("the design is read"));
    let edges = drafted.specialist.graph["edges"]
        .as_array()
        .unwrap()
        .clone();
    let leads = |from: &str, to: &str| {
        edges
            .iter()
            .any(|edge| edge["from"] == from && edge["to"] == to && edge.get("when").is_none())
    };
    assert!(!leads("make_character_sheets", "make_tiles"));
    assert!(leads("brief_and_style", "make_tiles"));
    assert!(leads("make_character_sheets", "deliver"));
}

#[test]
fn a_run_whose_submissions_name_no_stage_is_still_stopped_at_the_most_refusals() {
    // A run launched without the validator's arguments: every request
    // reads as the design stage's, and the fix stage's count never moves.
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let folder = desk.dir.join(model_tools::DESIGNS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let asked = asked();
    let mut refusals = Refusals::default();
    for at in 1..=MOST_REFUSALS {
        assert_eq!(unit.service.refused_design(&asked.key()), None, "{at}");
        let request = json!({"submission": "not json"}).to_string();
        std::fs::write(folder.join(format!("{at}.request.json")), request).unwrap();
        refusals = unit.service.answer_designs(&desk, Some(&asked), refusals);
    }
    assert_eq!(refusals.fixes, 0);
    assert!(refusals.stopped);
    // No fix stage ran, so the notice doesn't say one did.
    let said = unit.service.refused_design(&asked.key()).unwrap();
    assert!(
        said.starts_with(&format!(
            "{GAVE_UP} {MOST_REFUSALS} times, so PolyWright stopped it. What was still wrong:"
        )),
        "{said}"
    );
}

#[test]
fn the_most_refusals_stop_the_run_of_the_agent_refused_never_another_for_the_same_call() {
    // The live setup run of 2026-11-10: six agents designed for the
    // proposal's one call, and the Composer's third refusal stopped the
    // Sprite Artist's run, which then said only that it was cancelled.
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    let agent = |id: &str, name: &str| -> polywright_backend::tools::ProposedAgent {
        serde_json::from_value(json!({"id": id, "name": name, "purpose": "p", "why": "w"})).unwrap()
    };
    let (artist, composer) = (
        agent("sprite-artist", "Sprite Artist"),
        agent("composer", "Composer"),
    );
    unit.service
        .start_agents(&home, "call_p", &[artist, composer.clone()]);
    let started = unit.rig.backend.wait_started(2);
    let task_of = |name: &str| {
        let title = format!("Design the {name} agent");
        started
            .iter()
            .find(|request| request.title == title)
            .unwrap()
            .task
            .clone()
    };
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let folder = desk.dir.join(model_tools::DESIGNS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let request = json!({"submission": "not json"}).to_string();
    std::fs::write(folder.join("1.request.json"), request).unwrap();
    let asked = DesignAsk {
        args: composer.create_args(),
        id: Some("composer".to_owned()),
        said: String::new(),
        call: "call_p".to_owned(),
    };
    let before = Refusals {
        all: MOST_REFUSALS - 1,
        ..Refusals::default()
    };
    let refusals = unit.service.answer_designs(&desk, Some(&asked), before);
    assert_eq!(refusals.all, MOST_REFUSALS);
    assert!(refusals.stopped);
    let (composing, drawing) = (task_of("Composer"), task_of("Sprite Artist"));
    polywright_testkit::wait_until("the composer's run to stop", &mut || {
        unit.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Cancel(composing.clone()))
    });
    assert!(
        !unit
            .rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Cancel(drawing)),
        "the Sprite Artist's run goes on"
    );
    assert!(unit.service.refused_design(&asked.key()).is_some());
}
