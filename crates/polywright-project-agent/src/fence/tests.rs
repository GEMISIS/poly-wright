//! The panel designer's scope lock, write fence and recipes.

use std::collections::BTreeSet;

use chrono::Utc;
use polywright_backend::tools::DispatchArgs;
use polywright_core::panel::{PanelFile, PanelStorage, write_panel};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskStatus};
use polywright_core::workspace::ViewSpec;
use polywright_core::{ConversationId, TaskId};
use serde_json::json;

use super::*;
use crate::conversation::Conversation;
use crate::generate::{Designer, Generation, Progress};
use crate::tests::support::Rig;

fn ids(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

#[test]
fn a_scope_says_what_may_change_and_what_is_context() {
    let scope = Scope {
        panels: ids(&["roadmap"]),
        new: 1,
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
        "Existing panels you may change: none.\nNew panels you may create: at most 4.\nNo \
         other panel exists."
    );
}

#[test]
fn a_scope_lets_in_its_panels_and_as_many_new_ones_as_it_allows() {
    let scope = Scope {
        panels: ids(&["roadmap"]),
        new: 2,
        existing: ids(&["roadmap", "tests"]),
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
fn the_fence_keeps_docs_and_the_panels_the_run_owns() {
    let written: BTreeSet<&str> = ["architecture"].into();
    let owned = ids(&["architecture", "roadmap"]);
    let at = |path: &str| fenced(path, &written, &owned);
    assert_eq!(at("docs/architecture.md"), Fenced::Kept);
    assert_eq!(at("docs/deep/notes.md"), Fenced::Kept);
    assert_eq!(at(".polywright/panels/architecture.json"), Fenced::Kept);
    assert_eq!(
        at(".polywright/local/panels/architecture.json"),
        Fenced::Kept
    );
    assert_eq!(at(".polywright/panels/roadmap/roadmap.json"), Fenced::Kept);
    // Its file only PolyWright writes, from a builder's checked panel.
    assert_eq!(at(".polywright/panels/roadmap.json"), Fenced::Panel);
    assert_eq!(at(".polywright/panels/tests.json"), Fenced::Panel);
    assert_eq!(at(".polywright/panels/README.md"), Fenced::Panel);
    assert_eq!(
        at(".polywright/local/panels/tests/data.json"),
        Fenced::Panel
    );
    for out in [
        "src/App.tsx",
        "package.json",
        "docs",
        ".polywright/project.toml",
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
        created_at: Utc::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
    }
}

fn panel(id: &str) -> PanelFile {
    PanelFile {
        id: id.to_string(),
        title: id.to_string(),
        description: String::new(),
        a2ui: json!({"components": []}),
    }
}

#[test]
fn a_run_may_change_the_panels_its_task_names_and_starting_panels_none() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    write_panel(&root, PanelStorage::Committed, &panel("roadmap")).unwrap();
    write_panel(&root, PanelStorage::Local, &panel("tests")).unwrap();
    std::fs::write(root.join(".polywright/panels/broken.json"), "{").unwrap();
    let mut workspace = unit.rig.store.load_workspace().unwrap();
    workspace.views.push(ViewSpec {
        id: "open-todos".to_string(),
        title: "Open todos".to_string(),
        description: String::new(),
        a2ui: json!({"components": []}),
        accepted: true,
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
        }
    );
    let none = service.designer_scope(None, &["A new panel"]);
    assert!(none.panels.is_empty());

    // At creation, while the generation's designer works: new panels only.
    let id = ConversationId("c1".to_string());
    let generation = Generation {
        designer: Designer::Working(Progress::default()),
        ..Generation::default()
    };
    service.state().conversations.insert(
        id.clone(),
        Conversation {
            generation: Some(generation),
            ..Conversation::default()
        },
    );
    let starting = service.scope_of(&designer_task(Some("c1"), "Roadmap"));
    assert_eq!((starting.panels.len(), starting.new), (0, STARTING_PANELS));
    assert!(service.designing_for(&id));
    assert!(!service.designing_for(&ConversationId("c2".to_string())));
}

fn launch(specialist: &str) -> Launch {
    Launch {
        args: DispatchArgs {
            specialist: specialist.to_string(),
            title: "A tests panel".to_string(),
            task: "Show how the tests stand.".to_string(),
            constraints: vec!["Nothing else".to_string()],
            acceptance: Vec::new(),
        },
        definition: polywright_backend::SpecialistDefinition {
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
    }
}

#[test]
fn a_designer_is_given_its_scope_the_recipes_and_its_storage() {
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
    assert_eq!(names, ["project", "scope", "recipes", "storage"]);
    assert!(designer.context[1].1.contains("at most 1"));
    assert_eq!(designer.context[2].1, recipe_brief());
    assert_eq!(designer.context[3].1, "committed");
}

#[test]
fn the_recipes_name_every_starting_recipe() {
    let brief = recipe_brief();
    for recipe in [
        "architecture",
        "roadmap",
        "test-health",
        "api-surface",
        "dependencies",
        "decisions",
    ] {
        assert!(brief.contains(&format!("- {recipe}: ")), "{recipe}");
    }
    assert!(brief.contains("docs/architecture.md"));
    assert!(brief.is_ascii());
}

#[test]
fn the_fence_puts_back_what_a_designer_may_not_keep() {
    let unit = Rig::new(Vec::new()).unit();
    let vcs = &unit.rig.vcs;
    let record = designer_task(None, "Roadmap");
    let gathered = || Gathered {
        added: vec![("roadmap".to_string(), "Roadmap".to_string())],
        owned: ids(&["roadmap"]),
        ..Gathered::default()
    };
    // Nothing changed outside: nothing to put back.
    *vcs.dirty.lock().unwrap() = vec![
        "docs/roadmap.md".to_string(),
        ".polywright/panels/roadmap.json".to_string(),
    ];
    let mut clean = gathered();
    unit.service.fence(&record, &mut clean);
    assert_eq!(clean, gathered());
    assert_eq!(vcs.calls(), ["status"]);

    *vcs.dirty.lock().unwrap() = vec![
        "docs/roadmap.md".to_string(),
        "src/App.tsx".to_string(),
        ".polywright/panels/tests.json".to_string(),
        "package.json".to_string(),
    ];
    let mut fenced = gathered();
    unit.service.fence(&record, &mut fenced);
    assert_eq!(fenced.reverted, [".polywright/panels/tests.json"]);
    assert_eq!(fenced.kept_out, ["src/App.tsx", "package.json"]);
    assert_eq!(fenced.unfenced, None);
    assert_eq!(
        vcs.calls().last().unwrap(),
        "revert .polywright/panels/tests.json src/App.tsx package.json"
    );

    // When git cannot put them back, or list them, the task says so.
    vcs.fail.set("revert");
    let mut stuck = gathered();
    unit.service.fence(&record, &mut stuck);
    assert!(stuck.kept_out.is_empty());
    assert_eq!(
        stuck.unfenced.as_deref(),
        Some("git revert failed: a test failure")
    );
    vcs.fail.set("status");
    let mut blind = gathered();
    unit.service.fence(&record, &mut blind);
    assert_eq!(
        blind.unfenced.as_deref(),
        Some("git status failed: a test failure")
    );
}
