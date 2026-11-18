//! What a proposal needs first: made when the user builds it, in order,
//! by PolyWright itself or by an agent's task, and never twice.

use panel_spec::model::ModelInfo;
use polywright_context::ItemStore;
use polywright_core::conversation::MessageContent;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_proposal::{
    FieldSketch, ItemSketch, Main, NeedFirst, ProposalBrief, ProposalState,
};
use polywright_core::task::TaskStatus;
use polywright_core::worker::Subject;
use polywright_core::{Event, TaskId};
use serde_json::json;

use super::build::BUILDS;
use super::build_tests::{build, building, id, listed, stands};
use super::needs::{LIVE_VIEW_AGENT, MAKES, NOT_MADE, made_by, sketched_kind};
use super::tests::brief;
use super::*;
use crate::panels::PANEL_DESIGNER;
use crate::tests::designer::{designed, finish, record};
use crate::tests::support::Harness;

/// The game's panel: it running live with Play, and the tuning to edit.
const GAMEPLAY: &str = "panel_id: gameplay\ntitle: Gameplay\nlayout: { split: { direction: \
    horizontal, a: live, b: values } }\ncomponents:\n  - slot: live\n    component: \
    view.preview_frame\n    props: { command: command/play }\n    controllers: [{ pack: ctl.run, \
    command: command/play, label: Play }]\n  - slot: values\n    component: view.field_grid\n    \
    bind: { item: \"tuning/default\" }\n    controllers: [ctl.field_edit]\n";

fn sketch(name: &str, holds: &str) -> FieldSketch {
    FieldSketch {
        name: name.to_owned(),
        holds: holds.to_owned(),
        about: format!("The {name}."),
    }
}

fn values(fields: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    fields.as_object().cloned().unwrap()
}

/// A tuning kind and its items, a stage linked to them, and the command
/// that plays the game: what PolyWright makes itself.
fn made_here() -> Vec<NeedFirst> {
    vec![
        NeedFirst::Kind {
            id: "tuning".to_owned(),
            fields: vec![
                sketch("name", "text"),
                sketch("gravity", "number"),
                sketch("lives", "integer"),
                sketch("double_jump", "boolean"),
                sketch("mode", "easy | hard"),
                sketch("notes", "a few words"),
            ],
            why: "the physics numbers are constants in the code".to_owned(),
        },
        NeedFirst::Items {
            kind: "tuning".to_owned(),
            items: vec![
                ItemSketch {
                    id: "default".to_owned(),
                    name: "Default".to_owned(),
                    fields: values(json!({"gravity": 0.5, "mode": "hard"})),
                    links: serde_json::Map::new(),
                },
                ItemSketch {
                    id: "moon".to_owned(),
                    name: "Moon".to_owned(),
                    ..ItemSketch::default()
                },
            ],
            why: "today's values".to_owned(),
        },
        NeedFirst::Command {
            id: "play".to_owned(),
            title: "Play".to_owned(),
            argv: vec!["./build/game".to_owned()],
            why: "to run the game".to_owned(),
        },
    ]
}

/// The gameplay proposal's brief, needing `needs` first.
fn gameplay(needs: Vec<NeedFirst>) -> ProposalBrief {
    ProposalBrief {
        title: "Gameplay".to_owned(),
        panel_id: "gameplay".to_owned(),
        main: Some(Main {
            component: "view.preview_frame".to_owned(),
            what: "the game, running".to_owned(),
        }),
        needs_first: needs,
        ..brief()
    }
}

fn coder_task(title: &str) -> NeedFirst {
    NeedFirst::Task {
        specialist: "coder".to_owned(),
        title: title.to_owned(),
        what: "Load gravity from the tuning item.".to_owned(),
        reads: Vec::new(),
    }
}

/// The task next started in `h`, with what it was asked.
fn started(h: &mut Harness) -> (TaskId, polywright_backend::TaskRequest) {
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    (task, request)
}

#[test]
fn what_polywright_makes_itself_is_made_before_the_panel_is_built() {
    let mut h = building(Some(gameplay(made_here())), Some(GAMEPLAY)).start();
    h.open();
    build(&h);
    // Nothing waits on an agent: the next task is the panel's own build.
    let (task, request) = started(&mut h);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    assert!(request.constraints.contains(&format!("{BUILDS}pp_build.")));
    let kept = listed(&mut h, &|all| {
        stands(all, |state| matches!(state, ProposalState::Building { .. }))
    });
    assert_eq!(kept[0].made, 3, "each need is made, once");
    // The kind, with exactly the fields the proposal shows.
    let kinds = h.rig.store.inner.load_kinds().unwrap();
    let tuning = kinds.iter().find(|kind| kind.id.as_str() == "tuning");
    let tuning = serde_json::to_value(tuning.expect("the kind was added")).unwrap();
    let fields = &tuning["fields"]["properties"];
    assert_eq!(fields["gravity"]["type"], "number");
    assert_eq!(fields["lives"]["type"], "integer");
    assert_eq!(fields["double_jump"]["type"], "boolean");
    assert_eq!(fields["mode"]["enum"], json!(["easy", "hard"]));
    assert_eq!(fields["notes"]["type"], "string");
    assert_eq!(fields["gravity"]["description"], "The gravity.");
    // Its item, called what the proposal calls it, and the command.
    let items = h.rig.store.inner.load_all_items().unwrap();
    let field = |key: &str, field: &str| {
        let item = items.iter().find(|item| item.key().to_string() == key);
        item.and_then(|item| item.fields.get(field).cloned())
    };
    assert_eq!(field("tuning/default", "name"), Some(json!("Default")));
    // With the values it was shown with: no item is made blank.
    assert_eq!(field("tuning/default", "gravity"), Some(json!(0.5)));
    assert_eq!(field("tuning/default", "mode"), Some(json!("hard")));
    assert_eq!(field("tuning/moon", "gravity"), None);
    assert_eq!(field("command/play", "title"), Some(json!("Play")));
    assert_eq!(field("command/play", "argv"), Some(json!(["./build/game"])));
    // The draft binds them, and checks against the project as it now is.
    let file = panel::panel_path(&request.workdir, PanelStorage::Committed, "gameplay");
    assert_eq!(std::fs::read_to_string(file).unwrap(), GAMEPLAY);
    finish(&h, &task, TaskStatus::Succeeded, &designed(&[], &[]));
    h.message("the build's card", &|content| {
        matches!(content, MessageContent::TaskFinished { summary, .. }
            if summary.starts_with("Added Gameplay."))
    });
    h.stop();
}

#[test]
fn an_agent_s_part_is_a_task_and_the_build_goes_on_when_it_ends_well() {
    let needs = vec![coder_task("Read the tuning"), coder_task("Add a pause")];
    let rig = building(
        Some(ProposalBrief {
            main: None,
            ..gameplay(needs)
        }),
        Some(&super::tests::shots_spec("gameplay")),
    );
    let mut h = rig.start();
    let main = h.open();
    build(&h);
    // The first need is the coder's: its task, in the user's conversation.
    let (first, request) = started(&mut h);
    assert_eq!(
        (request.specialist.as_str(), request.title.as_str()),
        ("coder", "Read the tuning")
    );
    assert_eq!(request.instructions, "Load gravity from the tuning item.");
    assert!(request.constraints.contains(&format!("{MAKES}pp_build.")));
    assert_eq!(record(&h, &first).conversation, Some(main));
    let waiting = listed(&mut h, &|all| {
        stands(all, |state| matches!(state, ProposalState::Building { .. }))
    });
    assert_eq!(
        (waiting[0].made, &waiting[0].state),
        (
            0,
            &ProposalState::Building {
                task: first.clone()
            }
        )
    );
    // It fails: the build stops there, with the proposal open again.
    let failed = TaskStatus::Failed {
        message: "tests failed".to_owned(),
    };
    finish(&h, &first, failed, "");
    let stopped = listed(&mut h, &|all| {
        stands(all, |state| *state == ProposalState::Open)
    });
    assert_eq!(stopped[0].made, 0);
    h.sync();
    assert_eq!(
        h.rig.backend.started().len(),
        1,
        "nothing went on by itself"
    );
    // Build it again takes it up where it stopped.
    build(&h);
    let (again, request) = started(&mut h);
    assert_eq!(request.title, "Read the tuning");
    // Made, the build the user started goes on: the next need, then the
    // panel, with no further press.
    finish(&h, &again, TaskStatus::Succeeded, "Done.");
    let (second, request) = started(&mut h);
    assert_eq!(request.title, "Add a pause");
    finish(&h, &second, TaskStatus::Succeeded, "Done.");
    let (build_task, request) = started(&mut h);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    let building = listed(&mut h, &|all| {
        all.first().is_some_and(|one| one.made == 2)
            && stands(all, |state| matches!(state, ProposalState::Building { .. }))
    });
    assert_eq!(
        building[0].state,
        ProposalState::Building { task: build_task }
    );
    h.stop();
}

#[test]
fn a_live_view_is_the_coder_s_task_told_what_the_app_runs() {
    let mut needs = made_here();
    needs.push(NeedFirst::LiveView {
        command: "command/play".to_owned(),
        why: "to play it in the panel".to_owned(),
    });
    let mut h = building(Some(gameplay(needs)), Some(GAMEPLAY)).start();
    h.open();
    build(&h);
    let (task, request) = started(&mut h);
    assert_eq!(request.specialist, LIVE_VIEW_AGENT);
    assert_eq!(request.title, "Add a live view to command/play");
    for said in [
        "the app that command/play runs (`./build/game`)",
        "to play it in the panel",
        "only runs when `PIPEUI_VIEW` is set",
        "`polywright surface-test -- ./build/game` passes",
    ] {
        assert!(
            request.instructions.contains(said),
            "{said:?} in {}",
            request.instructions
        );
    }
    // It is given the live view protocol, as any such task is.
    let names: Vec<&str> = request
        .context
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(
        names.contains(&crate::live_view::LIVE_VIEW_PROTOCOL),
        "{names:?}"
    );
    let kept = listed(&mut h, &|all| {
        stands(all, |state| matches!(state, ProposalState::Building { .. }))
    });
    assert_eq!(kept[0].made, 3, "what PolyWright makes came first");
    // A stopped task leaves it open, as a failed one does.
    finish(&h, &task, TaskStatus::Cancelled, "");
    let stopped = listed(&mut h, &|all| {
        stands(all, |state| *state == ProposalState::Open)
    });
    assert_eq!(stopped[0].made, 3);
    h.stop();
}

#[test]
fn a_live_view_of_a_command_with_nothing_to_read_names_it_by_its_key() {
    // The command it runs was removed since the proposal was written.
    let needs = vec![NeedFirst::LiveView {
        command: "command/ghost".to_owned(),
        why: "to play it here".to_owned(),
    }];
    let rig = building(
        Some(ProposalBrief {
            main: None,
            ..gameplay(needs)
        }),
        Some(&super::tests::shots_spec("gameplay")),
    );
    let mut h = rig.start();
    h.open();
    build(&h);
    let (_, request) = started(&mut h);
    assert!(
        request
            .instructions
            .contains("the app that command/ghost runs (`command/ghost`)"),
        "{}",
        request.instructions
    );
    h.stop();
}

#[test]
fn a_need_that_cannot_be_made_stops_the_build_there_with_what_was_made_kept() {
    // The project changed since the proposal: its second need is items of
    // a kind that is gone, and its third names an agent there is none of.
    let needs = vec![
        made_here().remove(2),
        NeedFirst::Items {
            kind: "ghost".to_owned(),
            items: vec![ItemSketch {
                id: "one".to_owned(),
                name: "One".to_owned(),
                ..ItemSketch::default()
            }],
            why: "w".to_owned(),
        },
    ];
    let rig = building(Some(gameplay(needs)), Some(GAMEPLAY));
    let mut h = rig.start();
    h.open();
    build(&h);
    let refused = h.refused(&Subject::Settings);
    assert!(
        refused.starts_with(&format!("{NOT_MADE} (New ghost items (One): w): ")),
        "{refused}"
    );
    let kept = listed(&mut h, &|all| {
        stands(all, |state| *state == ProposalState::Open)
    });
    assert_eq!(kept[0].made, 1, "the command before it was made");
    assert!(h.rig.backend.started().is_empty(), "no task started");
    // Pressed again, the command is not made twice: it stops at the same
    // need, for the same reason.
    build(&h);
    assert_eq!(h.refused(&Subject::Settings), refused);
    let commands = h.rig.store.inner.load_all_items().unwrap();
    let plays = commands
        .iter()
        .filter(|item| item.key().to_string() == "command/play");
    assert_eq!(plays.count(), 1);
    let rig = h.stop();
    // A kind PolyWright keeps for itself can't be added again.
    let proposals = Proposals::new(&rig.project.root);
    proposals.change(&id(), |proposal| {
        proposal.made = 0;
        proposal.brief = Some(gameplay(vec![NeedFirst::Kind {
            id: "command".to_owned(),
            fields: vec![sketch("argv", "text")],
            why: "w".to_owned(),
        }]));
    });
    let mut h = rig.start();
    h.open();
    build(&h);
    let refused = h.refused(&Subject::Settings);
    assert!(
        refused.starts_with(&format!("{NOT_MADE} (A new kind, command (argv): w): ")),
        "{refused}"
    );
    let rig = h.stop();
    // An agent there is none of.
    let proposals = Proposals::new(&rig.project.root);
    proposals.change(&id(), |proposal| {
        proposal.made = 0;
        proposal.brief = Some(gameplay(vec![NeedFirst::Task {
            specialist: "wizard".to_owned(),
            title: "Cast".to_owned(),
            what: "Cast it.".to_owned(),
            reads: Vec::new(),
        }]));
    });
    let mut h = rig.start();
    h.open();
    build(&h);
    let refused = h.refused(&Subject::Settings);
    assert!(
        refused.starts_with(&format!("{NOT_MADE} (Cast, by wizard: Cast it.): ")),
        "{refused}"
    );
    h.stop();
}

#[test]
fn a_need_s_task_is_known_by_its_constraint_and_a_sketch_is_a_kind() {
    assert_eq!(made_by(&[]), None);
    assert_eq!(made_by(&[format!("{BUILDS}pp_build.")]), None);
    assert_eq!(made_by(&[format!("{MAKES}pp_build.")]), Some(id()));
    let kind = sketched_kind(
        "tile_set",
        &[sketch("theme", "town|cave"), sketch("size", "integer")],
        "the levels need tiles",
    );
    assert_eq!(
        (kind.id.as_str(), kind.name.as_str()),
        ("tile_set", "Tile set")
    );
    assert_eq!(kind.description, "the levels need tiles");
    // It is given a name, since it was sketched with none.
    assert_eq!(kind.fields[0].name, "name");
    assert_eq!(kind.fields[1].options.as_deref(), Some("town, cave"));
    assert_eq!(kind.fields[2].options, None);
    // A sketch with a title keeps it as its name, and a link is a link.
    let kind = sketched_kind(
        "level",
        &[sketch("title", "text"), sketch("tiles", "links:tile_set")],
        "w",
    );
    assert_eq!(kind.fields.len(), 1);
    assert_eq!(kind.fields[0].name, "title");
    assert_eq!(
        (
            kind.refs[0].name.as_str(),
            kind.refs[0].kind.as_str(),
            kind.refs[0].many
        ),
        ("tiles", "tile_set", true)
    );
    assert_eq!(sketched_kind("", &[], "").name, "");
}

#[test]
fn a_proposal_written_again_says_anew_what_is_to_be_made_and_other_ends_touch_nothing() {
    let unit = building(Some(gameplay(Vec::new())), Some(GAMEPLAY)).unit();
    let service = &unit.service;
    let proposals = &service.panels.proposals;
    proposals.change(&id(), |proposal| proposal.made = 2);
    let conversation = proposals.get(&id()).unwrap().conversation;
    service.set_proposal(&conversation, brief()).unwrap();
    assert_eq!(proposals.get(&id()).unwrap().made, 0);
    // A need's task for a proposal that is gone ends as any task.
    let work = tempfile::tempdir().unwrap();
    let mut other = crate::panels::tests::designer_task(work.path(), "shots");
    other.constraints = vec![format!("{MAKES}pp_gone.")];
    service.build_ended(&other, &TaskStatus::Succeeded, &Default::default());
    // An item of a kind with neither a name nor a title starts with none.
    assert!(service.model().kind("shot").is_some());
    let events = unit.events();
    let built = events
        .iter()
        .any(|event| matches!(event, Event::TaskUpdated(_)));
    assert!(!built, "nothing started");
}

#[test]
fn a_sketched_item_is_made_with_its_name_its_values_and_its_links() {
    let mut needs = made_here();
    needs.extend([
        NeedFirst::Kind {
            id: "stage".to_owned(),
            fields: vec![
                sketch("size", "integer"),
                sketch("tuning", "link:tuning"),
                sketch("also", "links: tuning"),
            ],
            why: "each stage has its own numbers".to_owned(),
        },
        NeedFirst::Items {
            kind: "stage".to_owned(),
            items: vec![ItemSketch {
                id: "first".to_owned(),
                name: "First".to_owned(),
                fields: values(json!({"size": 3})),
                links: values(json!({
                    "tuning": "tuning/default",
                    "also": ["tuning/default", "tuning/moon"],
                })),
            }],
            why: "one to start with".to_owned(),
        },
    ]);
    let mut h = building(Some(gameplay(needs)), Some(GAMEPLAY)).start();
    h.open();
    build(&h);
    let _ = started(&mut h);
    let items = h.rig.store.inner.load_all_items().unwrap();
    let field = |key: &str, field: &str| {
        let item = items.iter().find(|item| item.key().to_string() == key);
        item.and_then(|item| item.fields.get(field).cloned())
    };
    // A kind sketched without a name is given one, so its item keeps what
    // it is called, and its links are links, each to what it was shown
    // linked to.
    assert_eq!(field("stage/first", "name"), Some(json!("First")));
    assert_eq!(field("stage/first", "size"), Some(json!(3)));
    assert_eq!(field("stage/first", "tuning"), None);
    let first = items
        .iter()
        .find(|item| item.key().to_string() == "stage/first");
    let linked: Vec<String> = first
        .unwrap()
        .refs
        .iter()
        .map(|to| format!("{} {}/{}", to.name, to.kind.as_str(), to.id.0))
        .collect();
    assert_eq!(
        linked,
        [
            "also tuning/default",
            "also tuning/moon",
            "tuning tuning/default"
        ]
    );
    h.stop();
}

/// The coder's task that makes the code read `tuning/default`.
fn reading_task() -> NeedFirst {
    NeedFirst::Task {
        specialist: "coder".to_owned(),
        title: "Read the tuning".to_owned(),
        what: "Make the game read gravity from the tuning item.".to_owned(),
        reads: vec!["tuning/default".to_owned()],
    }
}

/// How the task `task` ended, once it has.
fn ended(h: &Harness, task: &TaskId) -> TaskStatus {
    polywright_testkit::wait_until("the task to end", &mut || {
        record(h, task).status.is_terminal()
    });
    record(h, task).status
}

/// Wait for the proposal to be open again with `made` of its needs made.
fn open_again(h: &mut Harness, made: usize) {
    listed(h, &|all| {
        all.iter()
            .any(|kept| kept.state == ProposalState::Open && kept.made == made)
    });
}

#[test]
fn a_task_that_reads_items_is_handed_them_and_must_leave_them_bound() {
    let mut needs = made_here();
    needs.push(reading_task());
    let mut h = building(Some(gameplay(needs)), Some(GAMEPLAY)).start();
    h.open();
    build(&h);
    let (first, request) = started(&mut h);
    // It is told where the item's values go, after its own words, and is
    // handed the item with the values it was made with.
    let told = &request.instructions;
    assert!(told.starts_with("Make the game read gravity from the tuning item.\n\n"));
    for said in [
        "never from `.polywright/`",
        "- tuning/default: its values file is `data/tuning/default.json`",
        "a constant marked `polywright: tuning/default.<field>`",
    ] {
        assert!(told.contains(said), "{said:?} in {told}");
    }
    let items = request.context.iter().find(|(name, _)| name == "items");
    let items = &items.expect("the item is handed over").1;
    assert!(items.contains("tuning/default"), "{items}");
    assert!(items.contains("0.5"), "{items}");
    // It ends saying it is done, with nothing binding the item to the
    // code: that is not done. Nothing lands and the build stops there.
    finish(&h, &first, TaskStatus::Succeeded, "Done.");
    let TaskStatus::Failed { message } = ended(&h, &first) else {
        panic!("it was kept");
    };
    open_again(&mut h, 3);
    assert_eq!(
        message,
        format!(
            "tuning/default are not bound to the code. {}",
            crate::code_rules::UNBOUND
        )
    );
    // Asked again, it reads the item's record out of PolyWright's own
    // folder: refused, however it is bound.
    build(&h);
    let (second, request) = started(&mut h);
    let write = |file: &str, text: &str| {
        let path = request.workdir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("data/tuning/default.json", r#"{"gravity": 0.5}"#);
    write(
        "src/game.py",
        "values = open(\".polywright/items/tuning/default.yaml\").read()\n",
    );
    finish(&h, &second, TaskStatus::Succeeded, "Done.");
    let TaskStatus::Failed { message } = ended(&h, &second) else {
        panic!("it was kept");
    };
    open_again(&mut h, 3);
    assert!(
        message.starts_with("src/game.py reads PolyWright's own .polywright/ folder"),
        "{message}"
    );
    h.stop();
}

#[test]
fn code_that_read_polywright_s_folder_before_is_not_the_task_s_to_answer_for() {
    let rig = building(
        Some(ProposalBrief {
            main: None,
            ..gameplay(vec![coder_task("Add a pause")])
        }),
        Some(&super::tests::shots_spec("gameplay")),
    );
    // The project's code read the folder before this task.
    let old = "values = open(\".polywright/items/tuning/default.yaml\").read()\n";
    let root = rig.project.root.clone();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/old.py"), old).unwrap();
    let mut h = rig.start();
    h.open();
    build(&h);
    let (task, request) = started(&mut h);
    std::fs::create_dir_all(request.workdir.join("src")).unwrap();
    std::fs::write(
        request.workdir.join("src/old.py"),
        format!("{old}pause = True\n"),
    )
    .unwrap();
    finish(&h, &task, TaskStatus::Succeeded, "Done.");
    assert_eq!(ended(&h, &task), TaskStatus::Succeeded);
    let (_, request) = started(&mut h);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    h.stop();
}

#[test]
fn a_kind_a_proposal_adds_is_one_the_panels_were_planned_with() {
    use polywright_core::jobs::Jobs;
    use polywright_core::store::StateStore;
    // With the project's jobs worked out, the kind joins what was offered.
    let rig = building(Some(gameplay(made_here())), Some(GAMEPLAY));
    rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    let mut h = rig.start();
    h.open();
    build(&h);
    let _ = started(&mut h);
    let jobs = h.rig.store.inner.load_jobs().unwrap().unwrap();
    assert_eq!(jobs.offered.kinds, ["tuning"]);
    h.stop();
    // That it could not be noted is said, and the kind is still made.
    let rig = building(Some(gameplay(made_here())), Some(GAMEPLAY));
    rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    rig.store.fail.set("save_jobs");
    let mut h = rig.start();
    h.open();
    build(&h);
    let (_, request) = started(&mut h);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    h.stop();
}

#[test]
fn where_values_go_is_said_only_for_a_task_that_reads_items() {
    use super::needs::bound_how;
    assert_eq!(bound_how(&[]), "");
    let said = bound_how(&["tuning/default".to_owned(), "odd".to_owned()]);
    assert!(said.contains("- tuning/default: its values file is `data/tuning/default.json`"));
    assert!(said.contains("- odd: its values file is `data/odd/.json`"));
}

#[test]
fn what_a_need_s_task_left_undone_is_kept_and_told_to_the_build() {
    use super::needs::left_undone;
    use polywright_core::report::{CheckedReport, CodeReport, Finding, TaskReport, Verdict};
    use polywright_core::task::TaskResult;
    // A coder's caveats and another agent's findings, each naming its task.
    let step = || json!({"outcome": "passed", "command": "make", "detail": ""});
    let answer = json!({
        "outcome": "done", "files": [],
        "verified": {"build": step(), "tests": step(), "run": step(), "exercise": step()},
        "beyond_focus": [], "blocked": [],
        "caveats": [" The items are still empty. "], "bindings": [],
    });
    let code = CodeReport::parse(&answer.to_string()).unwrap();
    let coded = TaskResult {
        report: Some(TaskReport::Code(Box::new(code))),
        ..TaskResult::default()
    };
    assert_eq!(
        left_undone("Read the tuning", &coded),
        ["Read the tuning: The items are still empty."]
    );
    let checked = TaskResult {
        report: Some(TaskReport::Checked(CheckedReport {
            verdict: Verdict::Pass,
            findings: vec![Finding {
                part: "tuning/default".to_owned(),
                problem: "its values were not saved".to_owned(),
                fix: "save them".to_owned(),
            }],
            report: String::new(),
            beyond_focus: Vec::new(),
        })),
        ..TaskResult::default()
    };
    let found = left_undone("Fill it", &checked);
    assert_eq!(
        found,
        ["Fill it: tuning/default: its values were not saved"]
    );
    assert_eq!(
        left_undone("T", &TaskResult::default()),
        Vec::<String>::new()
    );
    assert_eq!(super::build::left_said(&[]), "");
    // Kept with the proposal, one task's after another's, and the panel's
    // build is told, after its own words.
    let rig = building(Some(gameplay(made_here())), Some(GAMEPLAY));
    let proposals = Proposals::new(&rig.project.root);
    proposals.keep_left(&id(), &[]);
    assert_eq!(proposals.get(&id()).unwrap().left, Vec::<String>::new());
    proposals.keep_left(&id(), &left_undone("Read the tuning", &coded));
    proposals.keep_left(&id(), &["Fill it: two\nlines".to_owned()]);
    assert_eq!(
        proposals.get(&id()).unwrap().left,
        [
            "Read the tuning: The items are still empty.",
            "Fill it: two lines"
        ]
    );
    let mut h = rig.start();
    h.open();
    build(&h);
    let (_, request) = started(&mut h);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    let told = &request.instructions;
    assert!(
        told.starts_with("Build the panel gameplay as the user approved it"),
        "{told}"
    );
    assert!(
        told.ends_with(
            "say so in `left_out`, in the user's terms:\n- Read the tuning: The items are \
             still empty.\n- Fill it: two lines"
        ),
        "{told}"
    );
    h.stop();
}

#[test]
fn a_task_whose_item_is_gone_by_the_time_it_is_built_is_not_started() {
    // The project changed since the proposal: the item the task reads is
    // no longer there.
    let mut gone = reading_task();
    if let NeedFirst::Task { reads, .. } = &mut gone {
        *reads = vec!["tuning/gone".to_owned()];
    }
    let rig = building(
        Some(ProposalBrief {
            main: None,
            ..gameplay(vec![gone])
        }),
        Some(&super::tests::shots_spec("gameplay")),
    );
    let mut h = rig.start();
    h.open();
    build(&h);
    let refused = h.refused(&Subject::Settings);
    assert!(
        refused.starts_with(&format!("{NOT_MADE} (Read the tuning, by coder: ")),
        "{refused}"
    );
    assert!(refused.contains("tuning/gone"), "{refused}");
    assert!(h.rig.backend.started().is_empty(), "no task started");
    h.stop();
}
