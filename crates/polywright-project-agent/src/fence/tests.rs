//! The panel designer's scope lock and write fence.

use std::collections::BTreeSet;

use polywright_backend::tools::DispatchArgs;
use polywright_core::clock::Timestamp;
use polywright_core::panel::{PanelFile, PanelStorage, write_panel};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskStatus};
use polywright_core::workspace::ViewSpec;
use polywright_core::{ConversationId, TaskId};
use serde_json::json;

use super::*;
use crate::tests::support::Rig;

fn ids(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

#[test]
fn a_scope_says_what_may_change_and_what_is_context() {
    let scope = Scope {
        panels: ids(&["roadmap"]),
        new: 1,
        in_place: false,
        existing: ids(&["architecture", "roadmap", "tests"]),
    };
    assert_eq!(
        scope.words(),
        "Existing panels you may change: roadmap.\nNew panels you may create: at most 1.\nThese \
         panels are read-only context: don't change their files: architecture, tests."
    );
    let starting = Scope {
        new: STARTING_PANELS,
        ..Scope::default()
    };
    assert_eq!(
        starting.words(),
        "Existing panels you may change: none.\nNew panels you may create: at most 6.\nNo \
         other panel exists."
    );
}

#[test]
fn a_scope_lets_in_its_panels_and_as_many_new_ones_as_it_allows() {
    let scope = Scope {
        panels: ids(&["roadmap"]),
        new: 2,
        existing: ids(&["roadmap", "tests"]),
        in_place: false,
    };
    let mut owned = scope.panels.clone();
    assert_eq!(scope.refuses("roadmap", &mut owned), None);
    assert_eq!(
        scope.refuses("Not An Id", &mut owned),
        None,
        "checked later"
    );
    assert!(
        scope
            .refuses("tests", &mut owned)
            .unwrap()
            .starts_with("it is an existing panel this run may not change")
    );
    assert_eq!(scope.refuses("a", &mut owned), None);
    assert_eq!(scope.refuses("a", &mut owned), None, "the same one again");
    assert_eq!(scope.refuses("b", &mut owned), None);
    assert_eq!(
        scope.refuses("c", &mut owned),
        Some("this run may create at most 2 new panels".to_string())
    );
    assert_eq!(owned, ids(&["a", "b", "roadmap"]));
    let one = Scope {
        new: 1,
        ..Scope::default()
    };
    let mut owned = ids(&["x"]);
    assert_eq!(
        one.refuses("y", &mut owned),
        Some("this run may create at most 1 new panel".to_string())
    );
}

#[test]
fn the_fence_keeps_docs_and_the_panels_the_run_added() {
    let written: BTreeSet<&str> = ["architecture"].into();
    let at = |path: &str| fenced(path, &written);
    assert_eq!(at("docs/architecture.md"), Fenced::Kept);
    assert_eq!(at("docs/deep/notes.md"), Fenced::Kept);
    assert_eq!(at(".polywright/panels/architecture.yaml"), Fenced::Kept);
    assert_eq!(
        at(".polywright/local/panels/architecture.yaml"),
        Fenced::Kept
    );
    // Any other panel's file, and anything in a panel folder, goes back.
    assert_eq!(at(".polywright/panels/roadmap.yaml"), Fenced::Panel);
    assert_eq!(at(".polywright/panels/README.md"), Fenced::Panel);
    assert_eq!(
        at(".polywright/panels/architecture/data.json"),
        Fenced::Panel
    );
    for out in [
        "src/App.tsx",
        "package.json",
        "docs",
        ".polywright/project.toml",
        ".polywright/local/settings.toml",
        "README.md",
    ] {
        assert_eq!(at(out), Fenced::Out, "{out}");
    }
}

fn designer_task(conversation: Option<&str>, title: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_d".to_string()),
        conversation: conversation.map(|id| ConversationId(id.to_string())),
        specialist: PANEL_DESIGNER.to_string(),
        title: title.to_string(),
        instructions: "Make the Roadmap panel show the milestones.".to_string(),
        constraints: vec!["Leave TESTS alone".to_string()],
        workdir: "/w".into(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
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

fn panel(id: &str) -> PanelFile {
    PanelFile {
        id: id.to_string(),
        title: id.to_string(),
        description: String::new(),
        doc: json!({"components": []}),
    }
}

#[test]
fn a_run_may_change_the_panels_its_task_names_and_starting_panels_none() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    write_panel(&root, PanelStorage::Committed, &panel("roadmap")).unwrap();
    write_panel(&root, PanelStorage::Local, &panel("tests")).unwrap();
    std::fs::write(root.join(".polywright/panels/broken.yaml"), "{").unwrap();
    let mut workspace = unit.rig.store.load_workspace().unwrap();
    workspace.views.push(ViewSpec {
        id: "open-todos".to_string(),
        title: "Open todos".to_string(),
        description: String::new(),
        doc: json!({"components": []}),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    });
    unit.rig.store.save_workspace(&workspace).unwrap();
    let service = &unit.service;
    let existing = ids(&["open-todos", "roadmap", "tests"]);
    assert_eq!(service.existing_panels(), existing);

    // Later: one new panel, and the panels the task names, in any case.
    let later = service.scope_of(&designer_task(Some("c1"), "Open-Todos too"));
    assert_eq!(
        later,
        Scope {
            panels: ids(&["open-todos", "roadmap", "tests"]),
            new: NEW_PANELS,
            existing: existing.clone(),
            in_place: false,
        }
    );
    let none = service.designer_scope(&["A new panel"]);
    assert!(none.panels.is_empty());

    // A task the Project Agent dispatched changes the panels it names in
    // place and adds none. PolyWright's line saying so names no panel:
    // only the task's own words do.
    let line = crate::designer_route::IN_PLACE;
    let in_place = service.designer_scope(&["Retitle the roadmap", line]);
    assert_eq!(
        in_place,
        Scope {
            panels: ids(&["roadmap"]),
            new: 0,
            existing: existing.clone(),
            in_place: true,
        }
    );
    // The panel it names is its own, and no new one is.
    let mut owned = BTreeSet::new();
    assert_eq!(in_place.refuses("roadmap", &mut owned), None);
    assert_eq!(owned, ids(&["roadmap"]));
    assert_eq!(
        in_place.refuses("fresh", &mut owned).as_deref(),
        Some("this run may create at most 0 new panels")
    );

    // A new project's starting panels, PolyWright's own task: new panels
    // only, even when its title names one.
    let starting = TaskRecord {
        instructions: DESIGN_TASK.to_string(),
        ..designer_task(Some("c1"), "Roadmap")
    };
    let starting = service.scope_of(&starting);
    assert_eq!((starting.panels.len(), starting.new), (0, STARTING_PANELS));
}

fn launch(specialist: &str) -> Launch {
    Launch {
        args: DispatchArgs {
            copy: Vec::new(),
            repairing: None,
            specialist: specialist.to_string(),
            title: "A tests panel".to_string(),
            task: "Show how the tests stand.".to_string(),
            constraints: vec!["Nothing else".to_string()],
            acceptance: Vec::new(),
            live_view: false,
            items: Vec::new(),
            target: None,
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: None,
            slot: None,
            count: None,
            missing: false,
            file: None,
            inputs: Default::default(),
        },
        definition: polywright_backend::SpecialistDefinition {
            roles: Vec::new(),
            id: specialist.to_string(),
            name: specialist.to_string(),
            description: String::new(),
            read_only: false,
            graph: json!({}),
        },
        conversation: ConversationId("c1".to_string()),
        caller: None,
        scout: None,
        context: vec![("project".to_string(), "demo".to_string())],
        allow: Vec::new(),
        filing: false,
        resolving: None,
    }
}

#[test]
fn a_designer_is_given_its_scope_and_its_storage() {
    let unit = Rig::new(Vec::new()).unit();
    let mut coder = launch("coder");
    unit.service.designer_inputs(&mut coder);
    assert_eq!(coder.context.len(), 1, "other specialists are left alone");
    let mut designer = launch(PANEL_DESIGNER);
    unit.service.designer_inputs(&mut designer);
    let names: Vec<&str> = designer
        .context
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["project", "scope", "storage", "kinds", "workflow"]);
    assert!(designer.context[1].1.contains("at most 1"));
    assert_eq!(designer.context[2].1, "committed");
    assert!(
        designer.context[3]
            .1
            .starts_with("This project has no kinds of its own yet.")
    );
    assert_eq!(designer.context[4].1, crate::starting::NO_WORKFLOW);
}

#[test]
fn a_designer_while_setting_up_hears_how_each_agent_stands_now() {
    use polywright_core::creation::{AgentOutcome, CreationRecord, SetupAgent};
    let unit = Rig::new(Vec::new()).unit();
    let args: polywright_backend::tools::ProposeProjectArgs = serde_json::from_value(json!({
        "name": "n", "description": "d", "kind": "k", "rationale": "r",
        "workflow": [{"step": "score", "by": "agent", "who": "composer"}],
        "agents": [{"id": "composer", "name": "Composer", "purpose": "Scores.", "why": "w"}]
    }))
    .unwrap();
    let mut record = CreationRecord::started(
        polywright_core::conversation::CreatorMode::NewProject,
        "n",
        &ConversationId("c".to_string()),
        "p",
    );
    record.workflow = crate::starting::workflow_words(&args, &[]);
    record.accepted = Some(crate::starting::accepted_work(&args, &[]));
    let failed = SetupAgent {
        name: "Composer".to_string(),
        proposal: serde_json::to_value(&args.agents[0]).unwrap(),
        outcome: AgentOutcome::Failed("no model".to_string()),
    };
    record.agents.insert("composer".to_string(), failed);
    unit.service.begin_record(record);
    // The designer the gap review sends back is launched the same way:
    // its `workflow` is the one the project's other readers get.
    let mut designer = launch(PANEL_DESIGNER);
    unit.service.designer_inputs(&mut designer);
    let workflow = &designer.context[4].1;
    assert_eq!(workflow, &unit.service.workflow_input());
    assert!(
        workflow.starts_with(
            "- score:  -> , by the agent composer (not available: its setup failed)\n- \
             composer (Composer)"
        ),
        "{workflow}"
    );
    assert!(!workflow.contains("being set up"), "{workflow}");
}

#[test]
fn setting_up_a_designer_is_told_the_commands_made_items_first() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .begin_record(polywright_core::creation::CreationRecord::default());
    unit.service.state().project_map = Some(polywright_core::project_map::ProjectMap {
        workflows: vec![polywright_core::project_map::WorkflowCommand {
            stage: "test".to_string(),
            command: "cargo test".to_string(),
            source: String::new(),
        }],
        ..Default::default()
    });
    let mut designer = launch(PANEL_DESIGNER);
    unit.service.designer_inputs(&mut designer);
    let workflow = &designer.context[4].1;
    assert!(
        workflow.starts_with(crate::starting::NO_WORKFLOW),
        "{workflow}"
    );
    assert!(
        workflow.contains("- command/test (Run tests): `cargo test` [check]"),
        "{workflow}"
    );
    // Once set up, nothing is made; what there is is still told.
    unit.service
        .change_record(&mut |record| record.finished = true);
    unit.service.state().project_map = Some(polywright_core::project_map::ProjectMap {
        workflows: vec![polywright_core::project_map::WorkflowCommand {
            stage: "build".to_string(),
            command: "cargo build".to_string(),
            source: String::new(),
        }],
        ..Default::default()
    });
    let mut designer = launch(PANEL_DESIGNER);
    unit.service.designer_inputs(&mut designer);
    assert!(!designer.context[4].1.contains("command/build"));
    assert_eq!(unit.service.command_items().len(), 1);
}

#[test]
fn a_designer_may_create_each_new_panel_its_dispatch_names() {
    let unit = Rig::new(Vec::new()).unit();
    let mut designer = launch(PANEL_DESIGNER);
    designer.args.new_panels = ["level-editor", "sprite-editor", "level-editor", "Bad Id"]
        .map(str::to_string)
        .to_vec();
    unit.service.designer_inputs(&mut designer);
    let line = format!("{NEW_PANELS_LINE}level-editor, sprite-editor.");
    assert_eq!(
        designer.args.constraints,
        ["Nothing else".to_string(), line.clone()]
    );
    assert!(
        designer.args.new_panels.is_empty(),
        "kept as its constraint"
    );
    assert!(
        designer.context[1].1.contains("at most 2"),
        "{:?}",
        designer.context
    );
    // Read back from its record's constraints, as after a restart.
    let record = TaskRecord {
        constraints: vec![line],
        ..designer_task(Some("c1"), "Editors")
    };
    assert_eq!(unit.service.scope_of(&record).new, 2);
    // Never more than the cap, and never fewer than one.
    let many: Vec<String> = (0..9).map(|n| format!("tool-{n}")).collect();
    let line = new_panels_line(&many).unwrap();
    assert_eq!(new_panels_in(&[&line]).len(), MAX_NEW_PANELS);
    let named = format!("{NEW_PANELS_LINE}a, b, c, d, e, f, g, h.");
    assert_eq!(unit.service.designer_scope(&[&named]).new, MAX_NEW_PANELS);
    assert_eq!(new_panels_line(&["Bad Id".to_string()]), None);
    assert_eq!(unit.service.designer_scope(&["A panel"]).new, NEW_PANELS);
}

#[test]
fn a_new_panel_named_that_exists_already_is_one_to_change() {
    let unit = Rig::new(Vec::new()).unit();
    let root = &unit.rig.project.root;
    write_panel(root, PanelStorage::Committed, &panel("roadmap")).unwrap();
    let line = format!("{NEW_PANELS_LINE}roadmap, level-editor, sprite-editor.");
    let scope = unit.service.designer_scope(&[&line]);
    assert_eq!(scope.panels, ids(&["roadmap"]));
    assert_eq!(scope.new, 2);
}

#[test]
fn the_fence_puts_back_what_a_designer_may_not_keep() {
    use polywright_core::landing::{FileChange as Landed, Lander};
    let unit = Rig::new(Vec::new()).unit();
    let lander = &unit.rig.lander;
    let record = designer_task(None, "Roadmap");
    // The roadmap panel it added shows docs/roadmap.md.
    let gathered = || Gathered {
        added: vec![("roadmap".to_string(), "Roadmap".to_string())],
        shown_docs: ["docs/roadmap.md".to_string()].into(),
        ..Gathered::default()
    };
    // Without its workspace, the task says it could not be checked.
    let mut blind = gathered();
    unit.service.fence(&record, &mut blind);
    assert_eq!(
        blind.unfenced.as_deref(),
        Some("no workspace for task task_d")
    );

    // Nothing changed outside: nothing to put back.
    lander.open(&record.id).unwrap();
    lander.set_changes(
        &record.id,
        vec![
            Landed::Added("docs/roadmap.md".to_string()),
            Landed::Added(".polywright/panels/roadmap.yaml".to_string()),
        ],
    );
    let mut clean = gathered();
    unit.service.fence(&record, &mut clean);
    assert_eq!(clean, gathered());
    assert!(!lander.calls().iter().any(|call| call.starts_with("revert")));

    lander.set_changes(
        &record.id,
        vec![
            Landed::Added("docs/roadmap.md".to_string()),
            Landed::Added("docs/unshown.md".to_string()),
            Landed::Modified("src/App.tsx".to_string()),
            Landed::Added(".polywright/panels/tests.yaml".to_string()),
            Landed::Modified("package.json".to_string()),
        ],
    );
    let mut fenced = gathered();
    unit.service.fence(&record, &mut fenced);
    assert_eq!(fenced.reverted, [".polywright/panels/tests.yaml"]);
    assert_eq!(fenced.kept_out, ["package.json", "src/App.tsx"]);
    // A document no panel that lands shows goes back, named.
    assert_eq!(fenced.docs_back, ["docs/unshown.md"]);
    assert_eq!(fenced.unfenced, None);
    assert_eq!(
        lander.calls().last().unwrap(),
        "revert task_d .polywright/panels/tests.yaml package.json src/App.tsx docs/unshown.md"
    );

    // When they cannot be put back, or listed, the task says so.
    lander.set_changes(
        &record.id,
        vec![Landed::Modified("src/App.tsx".to_string())],
    );
    lander.fail("revert");
    let mut stuck = gathered();
    unit.service.fence(&record, &mut stuck);
    assert!(stuck.kept_out.is_empty());
    assert_eq!(
        stuck.unfenced.as_deref(),
        Some("couldn't revert a test path: a test failure")
    );
    lander.fail("changes");
    let mut blind = gathered();
    unit.service.fence(&record, &mut blind);
    assert_eq!(
        blind.unfenced.as_deref(),
        Some("couldn't changes a test path: a test failure")
    );
}

#[test]
fn a_fence_that_cannot_put_back_lands_only_what_it_allows() {
    use polywright_core::landing::{FileChange as Landed, Lander};
    let unit = Rig::new(Vec::new()).unit();
    let lander = &unit.rig.lander;
    let mut record = designer_task(None, "Roadmap");
    lander.open(&record.id).unwrap();
    lander.set_changes(
        &record.id,
        vec![
            Landed::Added("docs/roadmap.md".to_string()),
            Landed::Modified("src/App.tsx".to_string()),
            Landed::Modified(".git/hooks/pre-commit".to_string()),
        ],
    );
    lander.fail("revert");
    let mut gathered = Gathered {
        shown_docs: ["docs/roadmap.md".to_string()].into(),
        ..Gathered::default()
    };
    unit.service.fence(&record, &mut gathered);
    assert_eq!(gathered.allowed, Some(vec!["docs/roadmap.md".to_string()]));
    gathered.hold(&mut record);
    let held = record.landing.clone().unwrap();
    assert_eq!(held.fence, Some(vec!["docs/roadmap.md".to_string()]));
    assert_eq!(held.unfenced, None);
    unit.service.settle(&mut record);
    assert!(
        lander
            .calls()
            .contains(&"land task_d docs/roadmap.md".to_string()),
        "{:?}",
        lander.calls()
    );
    assert_eq!(record.disposition, TaskDisposition::Landed);
    assert_eq!(record.landing.unwrap().files, ["docs/roadmap.md"]);
}

#[test]
fn a_fence_that_cannot_tell_what_changed_lands_nothing() {
    use polywright_core::landing::Lander;
    let unit = Rig::new(Vec::new()).unit();
    let lander = &unit.rig.lander;
    let mut record = designer_task(None, "Roadmap");
    lander.open(&record.id).unwrap();
    lander.fail("changes");
    let mut gathered = Gathered::default();
    unit.service.fence(&record, &mut gathered);
    assert_eq!(gathered.allowed, None);
    gathered.hold(&mut record);
    let error = "couldn't changes a test path: a test failure";
    assert_eq!(
        record.landing.as_ref().unwrap().unfenced.as_deref(),
        Some(error)
    );
    unit.service.settle(&mut record);
    assert!(
        !lander.calls().iter().any(|call| call.starts_with("land")),
        "{:?}",
        lander.calls()
    );
    assert_eq!(record.disposition, TaskDisposition::Pending);
    let landing = record.landing.clone().unwrap();
    assert_eq!(landing.problem.as_deref(), Some(crate::land::NOT_FENCED));
    assert_eq!(landing.details.as_deref(), Some(error));
    // Landing it later is held the same way.
    lander.clear("changes");
    unit.service.land_task(&mut record);
    assert!(!lander.calls().iter().any(|call| call.starts_with("land")));

    // A fence that held lets everything through, and a task that is not
    // held lands as it always did.
    let clean = Gathered::default();
    clean.hold(&mut record);
    let mut free = designer_task(None, "Free");
    clean.hold(&mut free);
    assert_eq!(free.landing, None);
}
