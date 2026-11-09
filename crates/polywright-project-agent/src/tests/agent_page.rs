//! An agent's page: a project agent read from its file, a built-in one from
//! the catalog, and one there is no longer any of; and the changes made
//! there, checked before they are saved, kept as versions and recorded as
//! the user's decisions.

use polywright_backend::BackendError;
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::agent_versions::{self, AgentChange};
use polywright_core::decision::{DecidedBy, Door};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use polywright_core::{Command, Event};

use super::kinds::muse;
use super::routing::mine;
use super::support::*;
use crate::agent_page::{BACK_TO_DESIGN, BUILT_IN, NO_NAME, NO_VERSION, UNDO_IT, plain};
use crate::specialists::RETRY;

fn load(id: &str) -> Command {
    Command::AgentPage(AgentPageCommand::Load(id.to_string()))
}

fn save(agent: ProjectSpecialist, summary: &str) -> Command {
    Command::AgentPage(AgentPageCommand::Save {
        agent: Box::new(agent),
        summary: summary.to_string(),
    })
}

fn restore(id: &str, seq: u64) -> Command {
    Command::AgentPage(AgentPageCommand::Restore {
        agent: id.to_string(),
        seq,
    })
}

/// The next news for an agent's page.
fn page_news(h: &mut Harness) -> AgentPageEvent {
    match h.next("the page", &|e| matches!(e, Event::AgentPage(_))) {
        Event::AgentPage(event) => event,
        other => unreachable!("{other:?}"),
    }
}

/// The next page that arrives.
fn page(h: &mut Harness) -> AgentPage {
    match page_news(h) {
        AgentPageEvent::Loaded(page) => *page,
        other => unreachable!("{other:?}"),
    }
}

/// The next page saved.
fn saved(h: &mut Harness) -> AgentPage {
    match page_news(h) {
        AgentPageEvent::Saved(page) => *page,
        other => unreachable!("{other:?}"),
    }
}

/// The problems the next refusal names.
fn refused(h: &mut Harness) -> Vec<String> {
    match page_news(h) {
        AgentPageEvent::Refused { problems, .. } => problems,
        other => unreachable!("{other:?}"),
    }
}

/// A rig with the project agent `tidy` saved.
fn with_tidy() -> (Rig, ProjectSpecialist) {
    let rig = Rig::new(Vec::new());
    let tidy = mine("tidy", Vec::new(), true);
    rig.store.inner.save_specialist(&tidy).unwrap();
    (rig, tidy)
}

#[test]
fn a_project_agent_s_page_is_its_file_where_it_stands_and_what_it_can_run_on() {
    let (rig, tidy) = with_tidy();
    rig.backend.inner.on_models(Ok(vec![muse()]));
    let mut h = rig.start();
    h.send(load("tidy"));
    let shown = page(&mut h);
    assert!(!shown.built_in);
    assert_eq!(shown.specialist, tidy);
    assert_eq!(shown.summary.id, "tidy");
    assert_eq!(shown.summary.name, "tidy name");
    let stages: Vec<&str> = shown.stages.iter().map(|s| s.stage.as_str()).collect();
    assert_eq!(stages, ["inspect", "report"]);
    let models: Vec<&str> = shown.stages[0]
        .models
        .iter()
        .map(|model| model.name.as_str())
        .collect();
    assert_eq!(models, ["muse-spark-1.3"]);
    assert_eq!(shown.versions, vec![]);
    h.stop();
}

#[test]
fn without_the_catalog_a_page_offers_no_models() {
    let (rig, _) = with_tidy();
    rig.backend
        .inner
        .on_models(Err(BackendError::Unavailable("down".to_string())));
    let mut h = rig.start();
    h.send(load("tidy"));
    assert_eq!(page(&mut h).stages, vec![]);
    h.stop();
}

#[test]
fn a_built_in_agent_s_page_is_its_catalog_graph() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(load("coder"));
    let shown = page(&mut h);
    let coder = catalog().specialist("coder").unwrap().clone();
    assert!(shown.built_in);
    assert_eq!(shown.specialist.name, coder.name);
    assert_eq!(shown.specialist.graph, coder.graph);
    assert_eq!(shown.specialist.focus, None);
    assert!(shown.summary.built_in);
    assert_eq!(shown.stages, vec![]);
    h.stop();
}

#[test]
fn an_agent_there_is_none_of_is_refused_in_plain_words() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(load("nobody"));
    assert_eq!(
        page_news(&mut h),
        AgentPageEvent::Refused {
            agent: "nobody".to_string(),
            problems: vec![
                "There's no agent called \"nobody\" in this project any more.".to_string()
            ],
        }
    );
    h.stop();
}

#[test]
fn a_change_that_passes_the_check_is_saved_kept_and_recorded() {
    let (rig, tidy) = with_tidy();
    let root = rig.project.root.clone();
    let mut h = rig.start();
    let mut renamed = tidy.clone();
    renamed.name = "Tidy up".to_string();
    renamed.description = "  Tidies the code.  ".to_string();
    h.send(save(renamed, "Renamed it"));
    let shown = saved(&mut h);
    assert_eq!(shown.specialist.name, "Tidy up");
    assert_eq!(shown.specialist.description, "Tidies the code.");
    assert_eq!(shown.specialist.created_at, tidy.created_at, "kept");
    let stored = h.rig.store.inner.load_specialists().unwrap();
    assert_eq!(stored[0].name, "Tidy up");
    // The design first, then the change.
    let versions = agent_versions::list(&root, "tidy");
    let kept: Vec<(u64, AgentChange, &str)> = versions
        .iter()
        .map(|v| (v.seq, v.by, v.summary.as_str()))
        .collect();
    assert_eq!(
        kept,
        [
            (2, AgentChange::You, "Renamed it"),
            (1, AgentChange::Designed, ""),
        ]
    );
    assert_eq!(shown.versions, versions);
    // Recorded as the user's decision, before the page heard.
    let decision = h
        .all()
        .into_iter()
        .find_map(|e| match e {
            Event::DecisionRecorded(record) => Some(record),
            _ => None,
        })
        .expect("a decision");
    assert_eq!(decision.summary, "Changed the agent \"Tidy up\"");
    assert_eq!(decision.choice, "Renamed it");
    assert_eq!(decision.decided_by, DecidedBy::User);
    assert_eq!(decision.door, Door::TwoWay);
    assert_eq!(decision.revert.as_deref(), Some(UNDO_IT));
    assert!(h.count(&|e| matches!(e, Event::Agents(_))) >= 1);
    h.stop();
}

#[test]
fn a_change_the_check_refuses_is_not_written() {
    let (rig, tidy) = with_tidy();
    let root = rig.project.root.clone();
    rig.backend.inner.on_validate_graph(Ok(vec![
        "stages.inspect.max_iterations: must be at least 1".to_string(),
    ]));
    let mut h = rig.start();
    let mut broken = tidy.clone();
    broken.graph["stages"][0]["max_iterations"] = serde_json::json!(0);
    h.send(save(broken, "Changed the inspect stage's turn limit"));
    assert_eq!(
        refused(&mut h),
        ["stages.inspect.max_iterations: must be at least 1"]
    );
    assert_eq!(h.rig.store.inner.load_specialists().unwrap(), vec![tidy]);
    assert_eq!(agent_versions::list(&root, "tidy"), vec![]);
    h.stop();
}

#[test]
fn a_built_in_gone_or_nameless_agent_is_not_changed() {
    let (rig, tidy) = with_tidy();
    let mut h = rig.start();
    let mut coder = tidy.clone();
    coder.id = "coder".to_string();
    h.send(save(coder, "x"));
    assert_eq!(refused(&mut h), [BUILT_IN]);
    let mut gone = tidy.clone();
    gone.id = "gone".to_string();
    h.send(save(gone, "x"));
    assert_eq!(
        refused(&mut h),
        ["There's no agent called \"gone\" in this project any more."]
    );
    let mut nameless = tidy;
    nameless.name = "  ".to_string();
    h.send(save(nameless, "x"));
    assert_eq!(refused(&mut h), [NO_NAME]);
    h.stop();
}

#[test]
fn a_change_that_can_t_be_written_says_why() {
    let (rig, tidy) = with_tidy();
    let mut h = rig.start();
    h.rig.store.fail.set("save_specialist");
    let mut renamed = tidy;
    renamed.name = "Tidy up".to_string();
    h.send(save(renamed, "Renamed it"));
    let problems = refused(&mut h);
    assert!(
        problems[0].starts_with("Couldn't save the agent: "),
        "{problems:?}"
    );
    h.stop();
}

#[test]
fn a_kept_version_goes_back_checked_and_kept_again() {
    let (rig, tidy) = with_tidy();
    let root = rig.project.root.clone();
    let mut h = rig.start();
    let mut renamed = tidy.clone();
    renamed.name = "Tidy up".to_string();
    h.send(save(renamed, "Renamed it"));
    saved(&mut h);
    // Back to PolyWright's design.
    h.send(restore("tidy", 1));
    let shown = saved(&mut h);
    assert_eq!(shown.specialist.name, "tidy name");
    assert_eq!(shown.versions[0].summary, BACK_TO_DESIGN);
    assert_eq!(shown.versions.len(), 3);
    // Back to the user's own version.
    h.send(restore("tidy", 2));
    let shown = saved(&mut h);
    assert_eq!(shown.specialist.name, "Tidy up");
    assert_eq!(shown.versions[0].summary, "Went back to version 2");
    h.send(restore("tidy", 99));
    assert_eq!(refused(&mut h), [NO_VERSION]);
    assert_eq!(agent_versions::list(&root, "tidy").len(), 4);
    h.stop();
}

#[test]
fn an_agent_changed_outside_polywright_is_kept_as_it_was_before_a_change() {
    let (rig, tidy) = with_tidy();
    let root = rig.project.root.clone();
    let mut h = rig.start();
    let mut first = tidy.clone();
    first.name = "One".to_string();
    h.send(save(first, "Renamed it"));
    saved(&mut h);
    // Someone edits the file by hand.
    let mut by_hand = tidy.clone();
    by_hand.name = "By hand".to_string();
    h.rig.store.inner.save_specialist(&by_hand).unwrap();
    let mut second = by_hand;
    second.name = "Two".to_string();
    h.send(save(second, "Renamed it"));
    saved(&mut h);
    let by: Vec<AgentChange> = agent_versions::list(&root, "tidy")
        .iter()
        .map(|version| version.by)
        .collect();
    assert_eq!(
        by,
        [
            AgentChange::You,
            AgentChange::Earlier,
            AgentChange::You,
            AgentChange::Designed
        ]
    );
    h.stop();
}

#[test]
fn without_project_state_no_version_is_kept() {
    let unit = Rig::new(Vec::new()).without_state().unit();
    let root = unit.rig.project.root.clone();
    let tidy = mine("tidy", Vec::new(), true);
    unit.service.keep_version(&tidy, AgentChange::You, "x");
    assert_eq!(agent_versions::list(&root, "tidy"), vec![]);
}

#[test]
fn problems_read_as_what_to_do_on_the_page() {
    assert_eq!(
        plain(
            "Blueprint stage 'render' declares models that are not configured or capable for its \
             content. A compatible model is available as gpt-image-1; update the blueprint's \
             ordered model list to use it."
        ),
        "The render stage's models can't handle what it works with. gpt-image-1 can: choose it \
         in the stage's models."
    );
    assert_eq!(
        plain(&format!(
            "The agent creator's design cannot be used: its id \"x y\" is not kebab-case. {RETRY}"
        )),
        "its id \"x y\" is not kebab-case."
    );
    assert_eq!(
        plain(
            "Could not check the design with the task runner (down). Try create_specialist \
             again once it is reachable."
        ),
        "Could not check the design with the task runner (down). Try again once it's running."
    );
    assert_eq!(plain("stages.a: bad"), "stages.a: bad");
}

#[test]
fn without_the_project_s_kinds_a_page_offers_no_models() {
    let (rig, _) = with_tidy();
    rig.backend.inner.on_models(Ok(vec![muse()]));
    rig.store.fail.set("load_kinds");
    let mut h = rig.start();
    h.send(load("tidy"));
    assert_eq!(page(&mut h).stages, vec![]);
    h.stop();
}

#[test]
fn a_change_that_lets_the_agent_change_things_is_a_high_impact_decision() {
    let (rig, tidy) = with_tidy();
    let mut h = rig.start();
    let mut writer = tidy;
    writer.graph = super::routing::saved_graph(&["write_file"]);
    h.send(save(writer, "Let it write"));
    let shown = saved(&mut h);
    assert!(!shown.specialist.read_only);
    let decision = h
        .all()
        .into_iter()
        .find_map(|e| match e {
            Event::DecisionRecorded(record) => Some(record),
            _ => None,
        })
        .expect("a decision");
    assert_eq!(decision.impact, polywright_core::decision::Impact::High);
    h.stop();
}

#[test]
fn a_change_the_task_runner_cant_check_is_refused_with_why() {
    let (rig, tidy) = with_tidy();
    rig.backend
        .inner
        .on_validate_graph(Err(BackendError::Unavailable("down".to_string())));
    let mut h = rig.start();
    let mut renamed = tidy.clone();
    renamed.name = "Tidy up".to_string();
    h.send(save(renamed, "Renamed it"));
    let problems = refused(&mut h);
    assert!(
        problems[0].starts_with("Could not check the design with the task runner"),
        "{problems:?}"
    );
    assert_eq!(h.rig.store.inner.load_specialists().unwrap(), vec![tidy]);
    h.stop();
}

#[test]
fn a_version_that_cant_be_kept_never_stops_the_change() {
    let (rig, tidy) = with_tidy();
    let root = rig.project.root.clone();
    // Where versions are kept is a file, so none can be.
    let versions = root
        .join(polywright_core::MARKER_DIR)
        .join(agent_versions::VERSIONS_DIR);
    std::fs::create_dir_all(versions.parent().unwrap()).unwrap();
    std::fs::write(&versions, "not a folder").unwrap();
    let mut h = rig.start();
    let mut renamed = tidy;
    renamed.name = "Tidy up".to_string();
    h.send(save(renamed, "Renamed it"));
    assert_eq!(saved(&mut h).specialist.name, "Tidy up");
    assert_eq!(agent_versions::list(&root, "tidy"), vec![]);
    h.stop();
}

#[test]
fn a_change_without_an_output_stage_gets_one_from_the_repairs() {
    let (rig, tidy) = with_tidy();
    let mut h = rig.start();
    let mut bare = tidy;
    bare.graph = serde_json::json!({
        "title": "Mesh checker",
        "entry": "inspect",
        "stages": [
            {"name": "inspect", "model": {"models": [{"model": "muse-spark-1.3"}]}, "tools": ["read_file"]}
        ],
        "edges": []
    });
    h.send(save(bare, "Cut the report stage"));
    let shown = saved(&mut h);
    let stages = shown.specialist.graph["stages"].as_array().unwrap().len();
    assert!(stages > 1, "{}", shown.specialist.graph);
    h.stop();
}

#[test]
fn a_stage_whose_models_cant_make_its_media_is_told_which_can() {
    let (rig, tidy) = with_tidy();
    rig.backend
        .inner
        .on_models(Ok(vec![muse(), super::kinds::brush()]));
    let mut h = rig.start();
    let mut painter = tidy;
    painter.graph = serde_json::json!({
        "title": "Painter",
        "entry": "render",
        "layout": {"regions": [{"name": "picture", "accepts": ["image/*"]}]},
        "stages": [
            {"name": "render", "model": {"models": [{"model": "muse-spark-1.3"}]},
             "output_routing": {"image/*": "picture"},
             "mode": "output", "allow_complete": true, "require_output": true,
             "tools": ["submit_output"]}
        ],
        "edges": []
    });
    h.send(save(painter, "Paint"));
    let problems = refused(&mut h);
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("brush-1 can: choose it")),
        "{problems:?}"
    );
    h.stop();
}

#[test]
fn a_change_made_while_the_models_cant_be_listed_is_refused_with_why() {
    let (rig, tidy) = with_tidy();
    rig.backend
        .inner
        .on_models(Err(BackendError::Unavailable("down".to_string())));
    let mut h = rig.start();
    let mut renamed = tidy.clone();
    renamed.name = "Tidy up".to_string();
    h.send(save(renamed, "Renamed it"));
    let problems = refused(&mut h);
    assert!(
        problems[0].starts_with("Could not read which models"),
        "{problems:?}"
    );
    assert_eq!(h.rig.store.inner.load_specialists().unwrap(), vec![tidy]);
    h.stop();
}

#[test]
fn an_agent_whose_id_is_not_one_cannot_be_changed() {
    let rig = Rig::new(Vec::new());
    let odd = mine("Odd_Id", Vec::new(), true);
    rig.store.inner.save_specialist(&odd).unwrap();
    let mut h = rig.start();
    let mut renamed = odd.clone();
    renamed.name = "Odd one".to_string();
    h.send(save(renamed, "Renamed it"));
    let problems = refused(&mut h);
    assert!(problems[0].contains("is not kebab-case"), "{problems:?}");
    h.stop();
}

#[test]
fn a_stage_whose_models_the_user_changed_names_its_own_from_then_on() {
    use polywright_core::capability::roles::{Role, StageRole};
    let rig = Rig::new(Vec::new());
    let mut tidy = mine("tidy", Vec::new(), true);
    tidy.roles = vec![
        StageRole {
            stage: "inspect".to_string(),
            role: Role::Defined,
            reviews: None,
        },
        StageRole {
            stage: "report".to_string(),
            role: Role::Review,
            reviews: Some("inspect".to_string()),
        },
    ];
    rig.store.inner.save_specialist(&tidy).unwrap();
    let mut h = rig.start();
    let mut edited = tidy.clone();
    edited.graph["stages"][1]["model"]["models"] = serde_json::json!([{"model": "gpt-6.1-sol"}]);
    h.send(save(edited, "Report on GPT"));
    let shown = saved(&mut h);
    assert_eq!(shown.specialist.roles, tidy.roles[..1]);
    h.stop();
}

#[test]
fn an_edit_whose_role_cannot_be_expanded_is_refused_in_the_users_words() {
    let (rig, tidy) = with_tidy();
    let mut h = rig.start();
    let mut edited = tidy;
    edited.graph["stages"][0]["model_role"] = serde_json::json!("deep");
    h.send(save(edited, "A deep role"));
    let problems = refused(&mut h);
    assert!(
        problems[0].starts_with("This agent's stage inspect cannot be saved: "),
        "{problems:?}"
    );
    assert!(!problems[0].contains("create_specialist"), "{problems:?}");
    h.stop();
}
