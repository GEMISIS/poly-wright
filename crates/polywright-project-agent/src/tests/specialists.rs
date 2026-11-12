//! The agent creator end to end: create_specialist, the design's checks and
//! routing, the proposal and the user's answer, and the Agents list.

use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{CREATE_SPECIALIST, DISPATCH_SPECIALIST};
use polywright_core::capability::CapabilityStatus;
use polywright_core::conversation::MessageContent;
use polywright_core::decision::{AutonomyLevel, DecisionStatus};
use polywright_core::settings::UserSettings;
use polywright_core::setup::BackendStatus;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, SpecialistProposalId, Subject};
use polywright_testkit::wait_until;
use serde_json::json;

use super::kinds::muse;
use super::routing::*;
use super::support::*;
use crate::specialists::{ANSWERED, BUILT_IN, NO_PROPOSAL, NOT_READ_ONLY};
use crate::turn::STOPPED;

fn guide_me() -> UserSettings {
    UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    }
}

/// A rig whose Project Agent calls create_specialist with `args`, then
/// says "Done.".
fn create(args: serde_json::Value) -> Rig {
    Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Done."),
    ])
}

/// Start `rig`, ask for a specialist, and finish the agent creator's task
/// with `answer_text`.
fn designed(rig: Rig, answer_text: &str) -> Harness {
    designed_saying(rig, "Check my meshes", answer_text)
}

/// [`designed`], the user asking in the words `said`.
fn designed_saying(rig: Rig, said: &str, answer_text: &str) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, said);
    let task = h.task_started();
    answer(&h, &task, TaskStatus::Succeeded, answer_text);
    h
}

/// The create_specialist call's result.
fn result(h: &mut Harness) -> (String, bool) {
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Done.".to_string(),
        }
    });
    result_of(&h.requests(2)[1], "c")
}

/// Wait for the next proposal.
fn proposed(h: &mut Harness) -> (SpecialistProposalId, ProjectSpecialist, Vec<String>) {
    match h.next("a proposal", &|e| {
        matches!(e, Event::SpecialistProposed { .. })
    }) {
        Event::SpecialistProposed {
            proposal,
            specialist,
            issues,
        } => (proposal, specialist, issues),
        other => unreachable!("{other:?}"),
    }
}

fn agents(h: &mut Harness) -> Vec<polywright_core::specialist::AgentSummary> {
    match h.next("the agents", &|e| matches!(e, Event::Agents(_))) {
        Event::Agents(list) => list,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn a_read_only_design_is_saved_as_an_assumption_under_balanced() {
    let mut h = designed(
        create(creating(true, vec![])),
        &draft("mesh-checker", true, &["read_file"]),
    );
    let request = &h.rig.backend.started()[0];
    assert_eq!(request.specialist, "agent-creator");
    assert!(!request.unattended);
    // Its graph as the catalog has it, with the model tools added.
    let server = &request.graph["mcp_servers"][0];
    let args: Vec<String> = serde_json::from_value(server["args"].clone()).unwrap();
    assert_eq!(args[0], crate::model_tools::COMMAND);
    let mut graph = catalog().agent_creator.graph;
    let program = std::path::Path::new(server["command"].as_str().unwrap());
    polywright_agents::model_tools::with_model_tools(&mut graph, program, &args);
    assert_eq!(request.graph, graph);
    assert!(
        request
            .instructions
            .starts_with("Design a specialist for this purpose:\nCheck the game's meshes"),
        "{}",
        request.instructions
    );
    let names: Vec<&str> = request
        .context
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "project",
            "request",
            "kinds",
            "models",
            "resolved_models",
            "setup",
            "autonomy"
        ]
    );
    // A project PolyWright didn't set up says only how its work flows.
    let setup = &request.context[5].1;
    assert!(
        setup.starts_with("How the project's work flows, and which agent does each part:\n"),
        "{setup}"
    );
    h.message("the assumption", &|c| {
        matches!(c, MessageContent::Assumption { text, .. } if text == "Save the read-only specialist \"Mesh checker\" for this project")
    });
    let list = agents(&mut h);
    assert_eq!(list.len(), 4);
    assert_eq!(
        (list[3].id.as_str(), list[3].built_in),
        ("mesh-checker", false)
    );
    let (text, is_error) = result(&mut h);
    assert!(!is_error);
    assert!(text.starts_with("Saved it as an assumption, as the user's autonomy setting allows: the specialist \"Mesh checker\" is saved"), "{text}");
    assert!(
        text.contains("dispatch_specialist and the id \"mesh-checker\""),
        "{text}"
    );
    // Both stages keep their declared model list. The caller is told that
    // Leviath executes those choices in order.
    assert!(
        text.ends_with(
            "Stage model choices are declared in the blueprint and run in their listed order."
        ),
        "{text}"
    );
    let saved = h.rig.store.inner.load_specialists().unwrap();
    assert_eq!(saved.len(), 1);
    // Kept as PolyWright designed it, so its page can go back to it.
    let versions = polywright_core::agent_versions::list(&h.rig.project.root, &saved[0].id);
    assert_eq!(versions.len(), 1);
    assert_eq!(
        versions[0].by,
        polywright_core::agent_versions::AgentChange::Designed
    );
    // The shell the design tried to allow asks, both checked and saved.
    assert_eq!(saved[0].graph["tool_permissions"]["shell"], "ask");
    let checked = h.rig.backend.calls().into_iter().find_map(|c| match c {
        FakeBackendCall::ValidateGraph(graph) => Some(graph),
        _ => None,
    });
    // Leviath validates the graph exactly as authored, without PolyWright-only
    // stage-selection metadata.
    assert_eq!(checked, Some(saved[0].graph.clone()));
    h.stop();
}

/// Live run 7, the first at the default settings, had Leviath refuse every
/// agent creator: its model tools were left at ask, its validator among
/// them. The creator's launch names all four in its allow, and the spawn's
/// launch sends them.
#[test]
fn the_agent_creator_launched_at_the_default_settings_allows_its_model_tools() {
    use polywright_agents::model_tools::{
        CHECK_DESIGN, DESIGN_REFUSAL, FIND_MODELS, REGISTER_MIME_TYPE, model_tool_name,
    };
    let h = designed(
        create(creating(true, vec![])),
        &draft("mesh-checker", true, &["read_file"]),
    );
    let request = &h.rig.backend.started()[0];
    assert_eq!(request.specialist, "agent-creator");
    assert!(!request.run_without_asking);
    let launch = polywright_leviath::spawn_launch(request).expect("a launch that allows");
    assert_eq!(launch.get("unattended"), None, "{launch}");
    let sent: Vec<&str> = launch["allow"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    for tool in [
        FIND_MODELS,
        REGISTER_MIME_TYPE,
        CHECK_DESIGN,
        DESIGN_REFUSAL,
    ] {
        let name = model_tool_name(tool);
        assert!(
            request.allow.contains(&name),
            "{name} in {:?}",
            request.allow
        );
        assert!(sent.contains(&name.as_str()), "{name} in {launch}");
    }
}

#[test]
fn a_design_that_changes_files_is_proposed_routed_and_accepted() {
    let rig = create(creating(false, vec![obj_json()])).settings(guide_me());
    rig.backend.inner.on_models(Ok(vec![mesh_model(true)]));
    rig.backend.inner.on_validate_graph(Ok(Vec::new()));
    let mut blueprint: serde_json::Value = serde_json::from_str(&on_models(
        "mesh-fixer",
        json!([{"provider": "acme", "model": "mesh-1"}]),
        "",
    ))
    .unwrap();
    // The report stage also has tools, so the blueprint explicitly gives it
    // the same configured text capable model, which the user asked for.
    let report = &mut blueprint["graph"]["stages"][1];
    report["model"]["models"] = json!([{"provider": "acme", "model": "mesh-1"}]);
    report
        .as_object_mut()
        .map(|stage| stage.remove("model_role"));
    blueprint["graph"]["stages"][0]["tools"] = json!(["read_file", "write_file"]);
    let mut h = designed_saying(rig, "Fix my meshes with mesh-1", &blueprint.to_string());
    let (proposal, specialist, issues) = proposed(&mut h);
    assert_eq!(issues, Vec::<String>::new());
    assert!(!specialist.read_only);
    // No region of its graph takes the meshes it declared it reads, so no
    // stage needs a model for them: the need is not kept.
    assert_eq!(specialist.needs, Vec::new());
    // The graph's own declared choices are saved by bare name, the
    // provider Leviath's to pick; a project-wide route is not used to
    // rewrite the individual stages.
    assert_eq!(specialist.route, None);
    assert_eq!(
        specialist.model_reason,
        "PolyWright named acme/mesh-1 as mesh-1 by bare name: Leviath picks the provider, in \
         your order. PolyWright kept mesh-1 on the inspect stage: you asked for it. PolyWright \
         kept mesh-1 on the report stage: you asked for it."
    );
    assert_eq!(
        specialist.graph["stages"][0]["model"]["models"][0],
        json!({"model": "mesh-1"})
    );
    // Nothing is saved before the user answers.
    h.sync();
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.rig.reasoner.push(reply("Noted."));
    h.send(Command::AcceptSpecialist(proposal.clone()));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.summary, "Add the specialist \"Mesh checker\"");
    assert_eq!(decision.status, DecisionStatus::Accepted);
    // The accept's own answer names its proposal, before the list.
    let accepted = h.next("the accept's answer", &|e| {
        matches!(e, Event::SpecialistAccepted { .. })
    });
    assert_eq!(
        accepted,
        Event::SpecialistAccepted {
            proposal: proposal.clone()
        }
    );
    let list = agents(&mut h);
    assert_eq!(list[3].route, None);
    let text = later(&mut h, "Noted.");
    assert!(
        text.starts_with(&format!("{ANSWERED} The user accepted it: ")),
        "{text}"
    );
    assert!(
        text.ends_with(
            "Stage model choices are declared in the blueprint and run in their listed order."
        ),
        "{text}"
    );
    assert_eq!(
        h.rig.store.inner.load_specialists().unwrap()[0].id,
        "mesh-fixer"
    );
    let kept = polywright_core::agent_versions::list(&h.rig.project.root, "mesh-fixer");
    assert_eq!(kept.len(), 1, "kept as designed");
    h.send(Command::AcceptSpecialist(proposal.clone()));
    assert_eq!(
        h.refused(&Subject::Specialist(proposal.clone())),
        NO_PROPOSAL
    );
    h.send(Command::DeclineSpecialist(proposal.clone()));
    assert_eq!(h.refused(&Subject::Specialist(proposal)), NO_PROPOSAL);
    h.stop();
}

#[test]
fn guide_me_proposes_even_a_read_only_design_and_a_decline_says_so() {
    let rig = create(creating(true, vec![obj_json()])).settings(guide_me());
    let mut h = designed(rig, &draft("mesh-checker", true, &["read_file"]));
    let (proposal, specialist, _) = proposed(&mut h);
    assert!(specialist.read_only);
    assert_eq!(specialist.route, None, "no model reads meshes yet");
    h.rig.reasoner.push(reply("Noted."));
    h.send(Command::DeclineSpecialist(proposal));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.status, DecisionStatus::Rejected);
    assert_eq!(
        later(&mut h, "Noted."),
        format!(
            "{ANSWERED} The user declined the specialist \"Mesh checker\", so it was not saved. \
             Don't dispatch it; ask what they want instead."
        )
    );
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();
}

#[test]
fn a_design_with_problems_goes_back_twice_then_fails_plainly() {
    let rig = create(creating(true, vec![]));
    rig.backend
        .inner
        .on_validate_graph(Ok(vec!["stages.0: no usable provider".to_string()]));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let answer_text = draft("mesh-checker", false, &["shell"]);
    let first = h.task_started();
    answer(&h, &first, TaskStatus::Succeeded, &answer_text);
    // The user hears it goes back, in plain words, never the checker's raw
    // text; the creator gets the list and its own answer.
    let second = h.task_started();
    let notice = h.notice_message();
    assert_eq!(
        notice,
        "The agent creator is fixing a few things in its design (try 1 of 2)."
    );
    let fix = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(fix.title, "Fix the agent design");
    assert!(
        fix.instructions.contains(&format!(
            "submit the whole corrected definition:\n- stages.0: no usable provider\n- \
             {NOT_READ_ONLY}"
        )),
        "{}",
        fix.instructions
    );
    assert!(
        fix.instructions.ends_with(&answer_text),
        "{}",
        fix.instructions
    );
    answer(&h, &second, TaskStatus::Succeeded, &answer_text);
    let third = h.task_started();
    answer(&h, &third, TaskStatus::Succeeded, &answer_text);
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with(
            "The new agent couldn't be set up: its design still had problems after 3 tries \
             (stages.0: no usable provider;"
        ),
        "{text}"
    );
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();
}

#[test]
fn a_run_whose_fix_stage_is_refused_the_most_times_is_stopped_and_fails_with_the_problems() {
    let rig = create(creating(true, vec![]));
    rig.backend
        .inner
        .on_validate_graph(Ok(vec!["stages.0: no usable provider".to_string()]));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    let servers = request.graph["mcp_servers"].as_array().unwrap();
    let args = servers[0]["args"].as_array().unwrap();
    let desk = std::path::PathBuf::from(args[2].as_str().unwrap());
    let folder = desk.join(crate::model_tools::DESIGNS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    // Each submission is checked whole and refused for the same problem:
    // the design stage's two, which leave the run going, then the fix
    // stage's.
    let design = draft("mesh-checker", true, &["read_file"]);
    let fixes = crate::design_check::FIX_REFUSALS;
    let stages = ["design", "design"].into_iter().chain(std::iter::repeat_n(
        polywright_agents::model_tools::FIX_STAGE,
        fixes as usize,
    ));
    for (at, stage) in (1..).zip(stages) {
        assert!(
            !h.rig
                .backend
                .calls()
                .contains(&FakeBackendCall::Cancel(task.clone())),
            "{at}: still running"
        );
        let submission = json!({"submission": design, "stage": stage}).to_string();
        std::fs::write(folder.join(format!("{at}.request.json")), submission).unwrap();
        wait_until("the check's answer", &mut || {
            folder.join(format!("{at}.answer.json")).exists()
        });
        let text = std::fs::read_to_string(folder.join(format!("{at}.answer.json"))).unwrap();
        let verdict: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(verdict["ok"], false, "{at}: {verdict}");
    }
    // The last refusal stops the run, and its task fails with what was
    // still wrong, with no new run sent back to fix it.
    wait_until("the run is stopped", &mut || {
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Cancel(task.clone()))
    });
    answer(&h, &task, TaskStatus::Cancelled, "");
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with(&format!(
            "The new agent couldn't be set up: {} {} times, the last {fixes} after its fix \
             stage, so PolyWright stopped it. What was still wrong:\n- stages.0: no usable \
             provider",
            crate::design_check::GAVE_UP,
            crate::design_check::MOST_REFUSALS,
        )),
        "{text}"
    );
    assert_eq!(h.rig.backend.wait_started(1).len(), 1, "never sent back");
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();
}

/// A design whose working stage runs on `models`, with `reason` for it.
fn on_models(id: &str, models: serde_json::Value, reason: &str) -> String {
    let mut design: serde_json::Value =
        serde_json::from_str(&draft(id, true, &["read_file"])).unwrap();
    let stage = &mut design["graph"]["stages"][0];
    stage["model"] = json!({"models": models});
    stage
        .as_object_mut()
        .map(|stage| stage.remove("model_role"));
    design["model_reason"] = json!(reason);
    design.to_string()
}

#[test]
fn a_created_specialist_keeps_the_ordered_model_choices_from_its_blueprint() {
    // A text stage keeps both candidates, in the order the blueprint
    // wrote, the user having asked for the second in their own words.
    for reason in ["", "The user asked for GPT-5.5 for its long context."] {
        let models = json!([{"model": "muse-spark-1.3"}, {"model": "gpt-5.5"}]);
        let mut asked = creating(true, vec![]);
        asked["purpose"] = json!("Check the game's meshes for holes, on GPT-5.5");
        let rig = create(asked);
        rig.backend.inner.on_models(Ok(vec![muse()]));
        let said = "Check my meshes on GPT-5.5";
        let mut h = designed_saying(rig, said, &on_models("mesh-checker", models, reason));
        let (text, is_error) = result(&mut h);
        assert!(!is_error, "{text}");
        let saved = h.rig.store.inner.load_specialists().unwrap();
        let kept = "PolyWright kept gpt-5.5 on the inspect stage: you asked for it.";
        assert_eq!(saved[0].model_reason, format!("{reason} {kept}").trim());
        let stages = saved[0].graph["stages"].as_array().unwrap();
        assert_eq!(
            stages[0]["model"]["models"],
            json!([{"model": "muse-spark-1.3"}, {"model": "gpt-5.5"}])
        );
        assert_eq!(
            stages[1]["model"]["models"],
            json!(
                polywright_core::capability::roles::table()
                    .entries(polywright_core::capability::roles::Role::Fast)
            ),
            "output-stage choices are not copied from another stage"
        );
        assert_eq!(stages[0]["model"].get("allow_user_default"), None);
        assert_eq!(stages[1]["model"].get("allow_user_default"), None);
        h.stop();
    }
}

#[test]
fn a_proposal_that_cannot_be_saved_stays_open() {
    let rig = create(creating(false, vec![])).settings(guide_me());
    rig.store.fail.set("save_specialist");
    let mut h = designed(rig, &draft("mesh-checker", false, &["write_file"]));
    let (proposal, _, _) = proposed(&mut h);
    h.send(Command::AcceptSpecialist(proposal.clone()));
    let message = h.refused(&Subject::Specialist(proposal.clone()));
    assert!(
        message.starts_with("Couldn't save the specialist: "),
        "{message}"
    );
    h.rig.store.fail.clear("save_specialist");
    h.rig.reasoner.push(reply("Noted."));
    h.send(Command::AcceptSpecialist(proposal));
    let text = later(&mut h, "Noted.");
    assert!(text.contains("The user accepted it"), "{text}");
    h.stop();
}

/// What the Project Agent was told, as a message of its own, before it
/// said `text`: the user's answer to a proposal comes this way.
fn later(h: &mut Harness, text: &str) -> String {
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text: t } if t == text),
    );
    match last_item(h.rig.reasoner.requests().last().unwrap()) {
        polywright_backend::TurnItem::User { text, .. } => text,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_assumed_design_that_cannot_be_saved_is_an_error() {
    let rig = create(creating(true, vec![]));
    rig.store.fail.set("save_specialist");
    let mut h = designed(rig, &draft("mesh-checker", true, &["read_file"]));
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with("Could not save the new specialist: "),
        "{text}"
    );
    h.stop();
}

#[test]
fn routing_says_when_no_model_can_handle_the_content_or_the_catalog_is_unreadable() {
    let mut mesh_need = obj_json();
    mesh_need["mime"] = json!("model/x-mesh");
    let mut blueprint: serde_json::Value =
        serde_json::from_str(&draft("mesh-checker", true, &["read_file"])).expect("draft is JSON");
    blueprint["graph"]["layout"]["regions"] = json!([taking("meshes", "model/x-mesh")]);
    blueprint["graph"]["stages"][0]["layout"] = blueprint["graph"]["layout"].clone();
    let mut h = designed(
        create(creating(true, vec![mesh_need.clone()])),
        &blueprint.to_string(),
    );
    // Neither stage can call tools without a model. The saved agent waits,
    // and the user is asked whether the scout may look for one.
    let event = h.next("the request", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    });
    let Event::CapabilityNeeded {
        for_what, status, ..
    } = event
    else {
        unreachable!("{event:?}")
    };
    assert_eq!(for_what, "Mesh checker (inspect stage)");
    assert_eq!(status, CapabilityStatus::Unknown);
    let (text, _) = result(&mut h);
    assert!(
        text.ends_with(
            "Stage model choices are declared in the blueprint and run in their listed order."
        ),
        "{text}"
    );
    h.stop();
    let rig = create(creating(true, vec![mesh_need]));
    rig.backend
        .inner
        .on_models(Err(BackendError::Transport("reset".to_string())));
    let mut h = designed(rig, &blueprint.to_string());
    // Not the design's fault: it doesn't go back to the creator.
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert_eq!(
        text,
        "Could not read which models the task runner can use (could not reach the backend: reset)."
    );
    assert_eq!(h.rig.backend.wait_started(1).len(), 1);
    h.stop();
}

#[test]
fn a_design_that_cannot_be_used_goes_back_as_an_error() {
    let ids = ["c1", "c2", "c3"];
    let mut steps: Vec<Step> = ids
        .iter()
        .map(|id| calls(vec![call(id, CREATE_SPECIALIST, creating(true, vec![]))]))
        .collect();
    steps.push(reply("Done."));
    let mut h = Rig::new(steps).start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let long = "m".repeat(41);
    // c1: the run failed, which a new design would not fix.
    // c2: three answers it can't use, each sent back, then an error.
    // c3: a built-in's id, sent back; then the check can't be made.
    let answers: [(TaskStatus, String); 6] = [
        (
            TaskStatus::Failed {
                message: "out of turns".to_string(),
            },
            String::new(),
        ),
        (
            TaskStatus::Succeeded,
            "Here is a nice specialist.".to_string(),
        ),
        (TaskStatus::Succeeded, draft("Mesh Checker!", true, &[])),
        (TaskStatus::Succeeded, draft(&long, true, &[])),
        (TaskStatus::Succeeded, draft("coder", true, &[])),
        (TaskStatus::Succeeded, draft("mesh-checker", true, &[])),
    ];
    for (at, (status, text)) in answers.into_iter().enumerate() {
        let task = h.task_started();
        if at == 5 {
            h.rig
                .backend
                .inner
                .on_validate_graph(Err(BackendError::Unavailable("lev".to_string())));
        }
        answer(&h, &task, status, &text);
    }
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Done.".to_string(),
        }
    });
    let request = &h.requests(4)[3];
    let expected = [
        "The agent creator's run failed: out of turns, so there is no new specialist.",
        "The new agent couldn't be set up: its design still had problems after 3 tries (The \
         agent creator's design cannot be used: its id \"mmmm",
        "Could not check the design with the task runner (the backend is unavailable: lev).",
    ];
    for (id, start) in ids.iter().zip(expected) {
        let (text, is_error) = result_of(request, id);
        assert!(is_error, "{id}");
        assert!(text.starts_with(start), "{id}: {text}");
    }
    // The tries before the last say what went wrong in them.
    let fixes: Vec<String> = h.rig.backend.started()[2..4]
        .iter()
        .map(|request| request.instructions.clone())
        .collect();
    assert!(fixes[0].contains("- The agent creator's answer was not a specialist definition ("));
    assert!(fixes[1].contains("its id \"Mesh Checker!\" is not kebab-case"));
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();
}

#[test]
fn create_specialist_needs_what_any_task_needs() {
    let rig = Rig::with(
        vec![
            calls(vec![call("c", CREATE_SPECIALIST, creating(true, vec![]))]),
            reply("Done."),
        ],
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with("Leviath, which runs specialists, is not installed"),
        "{text}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_stop_while_checking_starts_no_creator() {
    let rig = create(creating(true, vec![]));
    rig.backend.fail.set("gate_probe");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let backend = h.rig.backend.clone();
    wait_until("the probe", &mut || {
        backend.calls().contains(&FakeBackendCall::Probe)
    });
    h.send(Command::StopTurn(conversation.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(1);
    h.turn_finished();
    h.say(&conversation, "Never mind");
    let (text, is_error) = result(&mut h);
    assert_eq!((text.as_str(), is_error), (STOPPED, true));
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn the_agents_list_has_routes_and_statuses() {
    let rig = Rig::new(Vec::new());
    let mut mesh_need = obj();
    mesh_need.mime = "model/x-mesh".to_string();
    let mut mesh_checker = mine("mesh-checker", vec![mesh_need], true);
    mesh_checker.graph["stages"][0]["model"]["models"] =
        json!([{"provider": "acme", "model": "mesh-1"}]);
    mesh_checker.graph["layout"]["regions"] = json!([taking("meshes", "model/x-mesh")]);
    mesh_checker.graph["stages"][0]["layout"] = mesh_checker.graph["layout"].clone();
    let mut tidy = mine("tidy", Vec::new(), false);
    tidy.route = Some(mesh_route());
    rig.store.inner.save_specialist(&mesh_checker).unwrap();
    rig.store.inner.save_specialist(&tidy).unwrap();
    let mut mesh_model = mesh_model(true);
    mesh_model.input_types.push("model/x-mesh".to_string());
    rig.backend
        .inner
        .on_models(Ok(vec![mesh_model, muse()]))
        .on_models(Err(BackendError::Transport("reset".to_string())));
    let mut h = rig.start();
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    let ids: Vec<(&str, bool)> = list.iter().map(|a| (a.id.as_str(), a.built_in)).collect();
    assert_eq!(
        ids,
        [
            ("coder", true),
            ("investigator", true),
            ("scaffolder", true),
            ("mesh-checker", false),
            ("tidy", false)
        ]
    );
    assert!(list[1].read_only);
    assert_eq!(list[0].needs, vec![]);
    assert_eq!(
        list[3].status,
        Some(CapabilityStatus::Available {
            route: mesh_route()
        })
    );
    assert_eq!(list[3].route, Some(mesh_route()));
    // Each stage stands on the models it declares: the report stage sees
    // the meshes too, and its Muse Spark reads them as text standing in.
    let stages: Vec<(&str, &[String])> = list[3]
        .stages
        .iter()
        .map(|stage| (stage.stage.as_str(), stage.stand_in_reads.as_slice()))
        .collect();
    assert_eq!(
        stages,
        [
            ("inspect", &[][..]),
            ("report", &["model/x-mesh".to_string()][..])
        ]
    );
    assert_eq!(list[3].blocked(), None);
    assert_eq!(
        (list[4].status.clone(), list[4].route.clone()),
        (None, None)
    );
    // The catalog cannot be read: no status, the saved route.
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    assert_eq!(
        (list[3].status.clone(), list[3].route.clone()),
        (None, None)
    );
    h.rig.store.fail.set("load_specialists");
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    assert_eq!(list.len(), 3);
    // Told before the list came.
    let warned = h.all().into_iter().any(|e| {
        matches!(e, Event::Notice { text, .. } if text.starts_with("Could not read this project's specialists: "))
    });
    assert!(warned);
    h.stop();
}

#[test]
fn without_project_state_only_the_built_in_agents_are_listed() {
    let mut h = Rig::new(Vec::new()).without_state().start();
    h.send(Command::LoadAgents);
    assert_eq!(agents(&mut h).len(), 3);
    h.stop();
}

#[test]
fn a_project_specialist_can_be_removed_and_a_built_in_one_cannot() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let mut h = rig.start();
    h.send(Command::RemoveSpecialist("coder".to_string()));
    assert_eq!(h.refused(&Subject::Settings), BUILT_IN);
    h.send(Command::RemoveSpecialist("nobody".to_string()));
    assert_eq!(
        h.refused(&Subject::Settings),
        "There's no specialist called \"nobody\" in this project."
    );
    h.rig.store.fail.set("remove_specialist");
    h.send(Command::RemoveSpecialist("tidy".to_string()));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Couldn't remove the specialist: ")
    );
    h.rig.store.fail.clear("remove_specialist");
    h.send(Command::RemoveSpecialist("tidy".to_string()));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.summary, "Removed the specialist \"tidy name\"");
    assert_eq!(agents(&mut h).len(), 3);
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    let notices = h.count(&|e| {
        matches!(
            e,
            Event::Notice {
                level: NoticeLevel::Warning,
                ..
            }
        )
    });
    assert_eq!(
        notices, 2,
        "a refusal's notice each, and none for the error"
    );
    h.stop();
}

#[test]
fn a_project_specialist_is_dispatched_with_its_own_graph() {
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("tidy"))]),
        reply("Reported."),
    ]);
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Tidy up");
    let started = h.rig.backend.wait_started(1);
    assert_eq!(started[0].specialist, "tidy");
    // Its report is held to the verdict's fields, what the launch sends is
    // declared on it (an input and a region each), and nothing else
    // changes.
    let mut sent = started[0].graph.clone();
    let declared: Vec<String> = sent["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| input["name"].as_str().unwrap().to_string())
        .collect();
    let regions: Vec<String> = sent["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|region| region["name"].as_str().unwrap().to_string())
        .collect();
    let context = started[0].context.iter().map(|(name, _)| name.clone());
    for name in ["task", "constraints", "acceptance"]
        .map(str::to_string)
        .into_iter()
        .chain(context)
    {
        assert!(declared.contains(&name), "{name} declared: {declared:?}");
        assert!(regions.contains(&name), "{name} has a region: {regions:?}");
    }
    let mut asked = saved_graph(&["read_file"]);
    crate::self_check::hold(&mut asked);
    for graph in [&mut sent, &mut asked] {
        let graph = graph.as_object_mut().unwrap();
        graph.remove("inputs");
        graph.remove("layout");
    }
    assert_eq!(sent, asked);
    assert!(started[0].unattended, "it may change files");
    // The Project Agent was offered it, and told what it is.
    let request = &h.requests(1)[0];
    assert!(
        block(request, "specialists")
            .contains("- tidy: does tidy work (designed for this project)")
    );
    h.stop();
}

#[test]
fn a_dispatch_names_the_projects_specialists_when_it_names_none_that_exist() {
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("poet"))]),
        reply("Reported."),
    ]);
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Write a poem");
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Reported."),
    );
    let (text, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error);
    assert_eq!(
        text,
        "There is no specialist called \"poet\". Choose one of: coder, investigator, scaffolder, tidy."
    );
    h.stop();
}

#[test]
fn a_project_specialist_removed_before_its_dispatch_is_confirmed_does_not_run() {
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("tidy"))]),
        reply("Reported."),
    ])
    .settings(guide_me());
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Tidy up");
    let question = h.question();
    h.rig.store.inner.remove_specialist("tidy").unwrap();
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Reported."),
    );
    let (text, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error);
    assert_eq!(text, "There is no specialist called \"tidy\" any more.");
    h.stop();
}
