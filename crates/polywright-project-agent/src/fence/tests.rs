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

#[test]
fn panel_state_and_local_files_are_never_a_builders() {
    let written: BTreeSet<&str> = ["roadmap"].into();
    let owned = ids(&["roadmap"]);
    for out in [
        ".polywright/pipeui/state/roadmap/history.json",
        ".polywright/local/pipeui/approvals.json",
        ".polywright/local/pipeui/ui/roadmap.json",
        ".polywright/local/settings.toml",
    ] {
        assert_eq!(fenced(out, &written, &owned), Fenced::Out, "{out}");
    }
}

#[test]
fn a_panel_folder_keeps_only_allowed_assets_within_their_caps() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let folder = root.join(".polywright/panels/roadmap");
    std::fs::create_dir_all(folder.join("transforms")).unwrap();
    let put =
        |name: &str, bytes: usize| std::fs::write(folder.join(name), vec![b'x'; bytes]).unwrap();
    put("transforms/a.js", 10);
    put("page.HTML", 10);
    put("logo.png", 10);
    put("tool.exe", 10);
    put("noext", 10);
    put("big.json", TEXT_ASSET_CAP as usize + 1);
    put("engine.wasm", TEXT_ASSET_CAP as usize + 1);
    std::fs::create_dir_all(folder.join("sub.js")).unwrap();
    let written: BTreeSet<&str> = ["roadmap"].into();
    let owned = ids(&["roadmap"]);
    let at = |path: &str| fenced_in(root, path, &written, &owned);
    let panel = |name: &str| format!(".polywright/panels/roadmap/{name}");
    for kept in [
        "transforms/a.js",
        "page.HTML",
        "logo.png",
        "engine.wasm",
        "gone.js",
    ] {
        assert_eq!(at(&panel(kept)), Fenced::Kept, "{kept}");
    }
    for out in ["tool.exe", "noext", "big.json", "sub.js"] {
        assert_eq!(at(&panel(out)), Fenced::Out, "{out}");
    }
    // The panel's file and paths outside a folder are as `fenced` says.
    assert_eq!(at(".polywright/panels/roadmap.json"), Fenced::Kept);
    assert_eq!(at(".polywright/panels/tests/a.js"), Fenced::Panel);
    assert_eq!(at("docs/a.exe"), Fenced::Kept);
    assert!(!asset_allowed(&folder.join("big.json")));
    let wasm = folder.join("huge.wasm");
    std::fs::write(&wasm, vec![0u8; WASM_ASSET_CAP as usize + 1]).unwrap();
    assert!(!asset_allowed(&wasm));
}

#[cfg(unix)]
#[test]
fn a_link_in_a_panel_folder_is_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(".polywright/panels/roadmap");
    std::fs::create_dir_all(&folder).unwrap();
    std::os::unix::fs::symlink("/etc/hosts", folder.join("hosts.txt")).unwrap();
    let written: BTreeSet<&str> = BTreeSet::new();
    let owned = ids(&["roadmap"]);
    assert_eq!(
        fenced_in(
            dir.path(),
            ".polywright/panels/roadmap/hosts.txt",
            &written,
            &owned
        ),
        Fenced::Out
    );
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
        landing: None,
        resolves: None,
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
    std::fs::write(root.join(".polywright/panels/broken.json"), "{").unwrap();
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
        }
    );
    let none = service.designer_scope(&["A new panel"]);
    assert!(none.panels.is_empty());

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
            specialist: specialist.to_string(),
            title: "A tests panel".to_string(),
            task: "Show how the tests stand.".to_string(),
            constraints: vec!["Nothing else".to_string()],
            acceptance: Vec::new(),
            live_view: false,
            items: Vec::new(),
            target: None,
            new_panels: Vec::new(),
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
        resolving: None,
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
    assert_eq!(
        names,
        [
            "project",
            "scope",
            "recipes",
            "storage",
            "kinds",
            "workflow",
            "capabilities"
        ]
    );
    assert_eq!(designer.context[6].1, CAPABILITIES_HEAD);
    assert!(designer.context[1].1.contains("at most 1"));
    assert_eq!(designer.context[2].1, recipe_brief());
    assert_eq!(designer.context[3].1, "committed");
    assert!(
        designer.context[4]
            .1
            .starts_with("This project has no kinds of its own yet.")
    );
    assert_eq!(designer.context[5].1, crate::starting::NO_WORKFLOW);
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
fn the_recipes_name_every_starting_recipe() {
    let brief = recipe_brief();
    for recipe in polywright_core::pipe_recipes::recipes() {
        assert!(
            brief.contains(&format!("- {}: ", recipe.name)),
            "{}",
            recipe.name
        );
    }
    assert!(brief.contains("- check-runner: "));
    assert!(brief.contains("- item-board: "));
}

#[test]
fn the_fence_puts_back_what_a_designer_may_not_keep() {
    use polywright_core::landing::{FileChange as Landed, Lander};
    let unit = Rig::new(Vec::new()).unit();
    let lander = &unit.rig.lander;
    let record = designer_task(None, "Roadmap");
    let gathered = || Gathered {
        added: vec![("roadmap".to_string(), "Roadmap".to_string())],
        owned: ids(&["roadmap"]),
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
            Landed::Added(".polywright/panels/roadmap.json".to_string()),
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
            Landed::Modified("src/App.tsx".to_string()),
            Landed::Added(".polywright/panels/tests.json".to_string()),
            Landed::Modified("package.json".to_string()),
        ],
    );
    let mut fenced = gathered();
    unit.service.fence(&record, &mut fenced);
    assert_eq!(fenced.reverted, [".polywright/panels/tests.json"]);
    assert_eq!(fenced.kept_out, ["package.json", "src/App.tsx"]);
    assert_eq!(fenced.unfenced, None);
    assert_eq!(
        lander.calls().last().unwrap(),
        "revert task_d .polywright/panels/tests.json package.json src/App.tsx"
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
        owned: ids(&["roadmap"]),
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

#[test]
fn the_designer_is_told_who_makes_each_kind_and_its_files() {
    use polywright_core::kind::{KindDef, KindRef};
    use polywright_core::store::ItemStore;
    let rig = Rig::new(Vec::new());
    for kind in [
        "id = \"shot\"\nname = \"Shot\"\n[[parts]]\nname = \"frame\"\naccepts = [\"image/*\"]\n",
        "id = \"note\"\nname = \"Note\"\n",
        "id = \"clip\"\nname = \"Clip\"\n",
    ] {
        let kind: KindDef = toml::from_str(kind).unwrap();
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let mut painter = crate::tests::routing::mine("painter", Vec::new(), false);
    painter.produces = vec![KindRef {
        kind: polywright_core::kind::KindId::new("shot").unwrap(),
        slot: None,
    }];
    painter.route = Some(polywright_core::capability::ModelRoute {
        provider: "meta".to_owned(),
        model: "muse-image-1.0".to_owned(),
    });
    rig.store.inner.save_specialist(&painter).unwrap();
    let unit = rig.unit();
    let editor: polywright_backend::tools::ProposedAgent = serde_json::from_value(json!({
        "id": "editor", "name": "Editor", "purpose": "Cuts.", "why": "Video.",
        "produces": [{"kind": "clip"}]
    }))
    .unwrap();
    unit.service
        .state()
        .starting_agents
        .insert("editor".to_owned(), editor);
    let text = unit.service.capabilities_text();
    assert!(text.starts_with(CAPABILITIES_HEAD), "{text}");
    assert!(
        text.contains("- shot: made by the agent painter, with meta/muse-image-1.0; its files: frame (image/*)"),
        "{text}"
    );
    assert!(text.contains("- note: no agent makes it"), "{text}");
    assert!(
        text.contains("- clip: made by the agent editor (being set up)"),
        "{text}"
    );
}
