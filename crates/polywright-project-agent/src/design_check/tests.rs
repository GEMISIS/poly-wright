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
        verdict(&self.checked_design(asked, submission))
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
fn each_check_on_the_desk_is_answered_and_the_most_refusals_stop_the_run() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let folder = desk.dir.join(model_tools::DESIGNS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let ask = |id: &str, submission: &str| {
        let request = json!({"submission": submission}).to_string();
        std::fs::write(folder.join(format!("{id}.request.json")), request).unwrap();
    };
    let answer = |id: &str| -> Value {
        let text = std::fs::read_to_string(folder.join(format!("{id}.answer.json"))).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    ask("1", "not json");
    ask("2", "not json either");
    let asked = asked();
    let refusals = unit.service.answer_designs(&desk, Some(&asked), 1);
    assert_eq!(refusals, 3);
    assert_eq!(answer("1")["ok"], false);
    assert_eq!(answer("2")["ok"], false);
    // The most refusals are kept for the task's end, which fails with
    // them; no design passes unchecked.
    let said = unit.service.refused_design(&asked.key()).unwrap();
    assert!(said.starts_with(GAVE_UP), "{said}");
    assert!(said.contains("is not a specialist definition"), "{said}");
    assert_eq!(unit.service.refused_design(&asked.key()), None, "said once");
    // Answered checks are not asked again; past the most refusals, a
    // submission is still refused.
    ask("3", "still not json");
    let refusals = unit.service.answer_designs(&desk, Some(&asked), refusals);
    assert_eq!(refusals, MOST_REFUSALS + 1);
    assert_eq!(answer("3")["ok"], false);
    // A run that wasn't asked for a design has each submission pass.
    ask("4", "not json");
    assert_eq!(unit.service.answer_designs(&desk, None, 0), 0);
    assert_eq!(answer("4"), json!({"ok": true}));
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
