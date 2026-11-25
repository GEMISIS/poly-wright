//! The panel builder's run: started by `set_panel` with a request or by a
//! person's ask, its answer compiled and kept, sent back once, and said
//! in full when it still doesn't fit.

use std::path::Path;

use polywright_agents::panel_builder::{FIXED, OF_PROJECT, OF_RUN, seeded};
use polywright_backend::TaskRequest;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::SET_PANEL;
use polywright_core::Command;
use polywright_core::conversation::MessageContent;
use polywright_core::panel::PanelStorage;
use polywright_core::store::StateStore;
use polywright_core::worker::PanelCommand;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::*;
use crate::tests::following::finish;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// A rig whose Project Agent calls `set_panel` with `args` as its call
/// `c`, then says a word.
fn asking(args: Value) -> Rig {
    let rig = Rig::new(vec![
        calls(vec![call("c", SET_PANEL, args)]),
        reply("Done."),
    ]);
    with_story(&rig);
    rig
}

/// The shots beside the picked shot, as the builder answers.
fn shots(id: &str) -> String {
    json!({
        "id": id,
        "title": "Shots",
        "description": "Every shot beside the one picked.",
        "layout": "columns",
        "areas": [{"list": "shot"}, {"item": "shot"}]
    })
    .to_string()
}

/// An answer that names a kind the project has none of.
fn scenes() -> String {
    json!({
        "id": "scenes",
        "title": "Scenes",
        "layout": "columns",
        "areas": [{"list": "scene"}]
    })
    .to_string()
}

/// What `request` gave the region `name`; empty when it gave none.
fn given<'a>(request: &'a TaskRequest, name: &str) -> &'a str {
    let found = request.context.iter().find(|(region, _)| region == name);
    found.map_or("", |(_, text)| text.as_str())
}

/// Wait for the next card of a panel made or changed: its panel, whether
/// it changed one, and what it says the panel shows.
fn card(h: &mut Harness) -> (String, bool, Vec<String>) {
    let made = h.message("a panel's card", &|content| {
        matches!(content, MessageContent::PanelMade(_))
    });
    match made.content {
        MessageContent::PanelMade(made) => (made.panel, made.changed, made.shows),
        other => unreachable!("{other:?}"),
    }
}

/// How many cards of a panel the conversation got.
fn cards(h: &mut Harness) -> usize {
    h.count(&|event| {
        matches!(
            event,
            Event::MessageAdded { message, .. }
                if matches!(message.content, MessageContent::PanelMade(_))
        )
    })
}

/// The ids of the panels the workspace lists.
fn listed(h: &Harness) -> Vec<String> {
    let workspace = h.rig.store.load_workspace().unwrap();
    workspace.views.into_iter().map(|view| view.id).collect()
}

/// A panel the workspace keeps that was not written as an arrangement.
fn old_panel(id: &str, about: &str) -> ViewSpec {
    ViewSpec {
        id: id.to_owned(),
        title: "Board".to_owned(),
        description: about.to_owned(),
        doc: json!({}),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    }
}

/// Start the asking rig's conversation and say a word: the builder's
/// first task.
fn started(h: &mut Harness) -> (polywright_core::ConversationId, TaskId) {
    let conversation = h.open();
    h.say(&conversation, "A panel for my shots");
    let task = h.task_started();
    (conversation, task)
}

#[test]
fn a_request_starts_the_builder_and_its_arrangement_becomes_the_panel() {
    let rig = asking(json!({"request": "Every shot beside the one picked", "summary": "shots"}));
    let mut h = rig.start();
    let (_, task) = started(&mut h);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, polywright_agents::PANEL_BUILDER_ID);
    assert_eq!(request.title, "Arrange Every shot beside the one picked");
    // It is given the project's regions and the request, in the order
    // they are sent, and nothing PolyWright gives every other task.
    let names: Vec<&str> = request
        .context
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let mut every = OF_PROJECT.to_vec();
    every.extend(OF_RUN);
    assert_eq!(names, every);
    assert_eq!(given(&request, REQUEST), "Every shot beside the one picked");
    assert_eq!(given(&request, CURRENT), "");
    assert_eq!(given(&request, PROBLEMS), "");
    // Its kinds are told with their items counted.
    let kinds = given(&request, KINDS);
    assert!(kinds.contains("shot (1 item)"), "{kinds}");
    assert!(kinds.contains("location (0 items)"), "{kinds}");
    assert_eq!(given(&request, PANELS), "(no panels yet)");
    // It only reads: nothing of it runs unattended.
    assert!(!request.unattended);

    finish(&h, &task, TaskStatus::Succeeded, &shots("shots"));
    let (said, failed) = result_of(&h.requests(2)[1], "c");
    assert!(!failed, "{said}");
    assert_eq!(
        said,
        "Made the panel \"shots\", \"Shots\". Every shot beside the one picked."
    );
    assert_eq!(listed(&h), ["shots"]);
    assert_eq!(h.rig.backend.started().len(), 1);
    // The conversation shows the panel as a card, with what it shows.
    let shows = ["In columns:", "  The shot items", "  The picked shot"];
    assert_eq!(
        card(&mut h),
        ("shots".to_owned(), false, shows.map(str::to_owned).to_vec())
    );
    assert_eq!(cards(&mut h), 1);
    h.stop();
}

#[test]
fn an_arrangement_that_does_not_fit_is_sent_back_once_with_its_problems() {
    let rig = asking(json!({"request": "My scenes"}));
    let mut h = rig.start();
    let (_, first) = started(&mut h);
    finish(&h, &first, TaskStatus::Succeeded, &scenes());
    let second = h.task_started();
    let request = h.rig.backend.started_task(&second);
    assert_eq!(request.title, "Arrange My scenes (second try)");
    // The second try reads what was wrong, in the arrangement's own
    // words, and the answer it was wrong in.
    let problems = given(&request, PROBLEMS);
    assert!(problems.starts_with("- areas[0]: "), "{problems}");
    assert!(problems.contains("scene"), "{problems}");
    assert!(problems.contains("character, location, shot"), "{problems}");
    assert!(given(&request, CURRENT).contains("list: scene"));
    assert_eq!(given(&request, REQUEST), "My scenes");
    assert!(listed(&h).is_empty());

    finish(&h, &second, TaskStatus::Succeeded, &shots("shots"));
    let (said, failed) = result_of(&h.requests(2)[1], "c");
    assert!(
        !failed && said.starts_with("Made the panel \"shots\""),
        "{said}"
    );
    assert_eq!(h.rig.backend.started().len(), 2);
    h.stop();
}

#[test]
fn a_second_arrangement_that_does_not_fit_is_said_in_full_and_nothing_changes() {
    let rig = asking(json!({"request": "My scenes"}));
    let mut h = rig.start();
    let (_, first) = started(&mut h);
    // The first answer isn't an arrangement at all; the second names a
    // kind that isn't there.
    finish(&h, &first, TaskStatus::Succeeded, "{\"id\": 7}");
    let second = h.task_started();
    let request = h.rig.backend.started_task(&second);
    let problems = given(&request, PROBLEMS);
    assert!(
        problems.starts_with("- The answer doesn't read as an arrangement: "),
        "{problems}"
    );
    assert_eq!(given(&request, CURRENT), "{\"id\": 7}");
    finish(&h, &second, TaskStatus::Succeeded, &scenes());
    let (said, failed) = result_of(&h.requests(2)[1], "c");
    assert!(failed, "{said}");
    assert!(
        said.starts_with(
            "The panel couldn't be arranged: its arrangement still doesn't fit the project after \
             two tries:\n- areas[0]: "
        ),
        "{said}"
    );
    assert!(said.contains("character, location, shot"), "{said}");
    assert!(said.ends_with("\nNo panel was made."), "{said}");
    // No third try, no panel, and no card of one.
    assert_eq!(h.rig.backend.started().len(), 2);
    assert!(listed(&h).is_empty());
    assert_eq!(cards(&mut h), 0);
    h.stop();
}

#[test]
fn a_panel_named_to_change_keeps_its_id_and_the_version_before() {
    let rig = Rig::new(vec![
        calls(vec![
            call(
                "a",
                SET_PANEL,
                json!({"id": "shots", "title": "Shots", "areas": [{"list": "shot"}]}),
            ),
            call(
                "b",
                SET_PANEL,
                json!({"request": "Show the picked shot too", "panel": "shots"}),
            ),
        ]),
        reply("Done."),
    ]);
    with_story(&rig);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "A panel for my shots");
    // The arrangement the Project Agent wrote itself has its card at once.
    let shows = ["In columns:".to_owned(), "  The shot items".to_owned()];
    assert_eq!(card(&mut h), ("shots".to_owned(), false, shows.to_vec()));
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    // The arrangement it changes is given whole, and listed.
    let current = given(&request, CURRENT);
    assert!(current.starts_with("id: shots\ntitle: Shots"), "{current}");
    assert_eq!(given(&request, PANELS), "shots: Shots. Shows shot.");
    assert_eq!(given(&request, REQUEST), "Show the picked shot too");
    // Whatever id the answer has, the panel named is the one changed.
    finish(&h, &task, TaskStatus::Succeeded, &shots("another"));
    let (said, failed) = result_of(&h.requests(2)[1], "b");
    assert!(!failed, "{said}");
    assert_eq!(
        said,
        "Changed the panel \"shots\", \"Shots\". Every shot beside the one picked.\nThe version \
         before is kept, so restore_panel puts it back."
    );
    assert_eq!(listed(&h), ["shots"]);
    // The change has a card of its own, saying so.
    let (panel, changed, shows) = card(&mut h);
    assert_eq!((panel.as_str(), changed), ("shots", true));
    assert_eq!(shows.len(), 3, "{shows:?}");
    let service_arrangements = h
        .rig
        .project
        .root
        .join(".polywright/arrangements/shots.yaml");
    let kept = std::fs::read_to_string(service_arrangements).unwrap();
    assert!(kept.contains("item: shot"), "{kept}");
    h.stop();
}

#[test]
fn set_panel_takes_exactly_one_way_and_a_panel_that_is_there() {
    let rig = Rig::new(vec![
        calls(vec![
            call("both", SET_PANEL, json!({"request": "x", "areas": []})),
            call(
                "neither",
                SET_PANEL,
                json!({"panel": "shots", "request": "  "}),
            ),
            call(
                "missing",
                SET_PANEL,
                json!({"request": "x", "panel": "nope"}),
            ),
            call(
                "unfit",
                SET_PANEL,
                json!({"id": "scenes", "title": "Scenes", "areas": [{"list": "scene"}]}),
            ),
        ]),
        reply("Done."),
    ]);
    with_story(&rig);
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![old_panel("board", "")],
        })
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Panels");
    h.turn_finished();
    let request = &h.requests(2)[1];
    assert_eq!(result_of(request, "both"), (BOTH.to_owned(), true));
    assert_eq!(result_of(request, "neither"), (NEITHER.to_owned(), true));
    assert_eq!(
        result_of(request, "missing"),
        (
            "There is no panel \"nope\" to change. The project's panels:\nboard: Board. Not \
             written as an arrangement."
                .to_owned(),
            true
        )
    );
    // An arrangement written in the call that doesn't fit is said at
    // once, and has no card.
    let (said, failed) = result_of(request, "unfit");
    assert!(failed, "{said}");
    assert!(said.starts_with("Nothing was saved: "), "{said}");
    assert_eq!(cards(&mut h), 0);
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_build_that_cannot_start_or_is_stopped_says_so() {
    // No project state: nothing can run.
    let rig = asking(json!({"request": "x"})).without_state();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "A panel");
    h.turn_finished();
    let (said, failed) = result_of(&h.requests(2)[1], "c");
    assert_eq!((said.as_str(), failed), (crate::calls::NO_STATE, true));
    h.stop();

    // A turn stopped while the backend was checked starts nothing.
    let rig = asking(json!({"request": "x"}));
    rig.backend.fail.set("gate_probe");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "A panel");
    let backend = h.rig.backend.clone();
    wait_until("the probe", &mut || {
        backend.calls().contains(&FakeBackendCall::Probe)
    });
    h.send(Command::StopTurn(conversation.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(1);
    h.turn_finished();
    h.say(&conversation, "Never mind");
    let (said, failed) = result_of(&h.requests(2)[1], "c");
    assert_eq!((said.as_str(), failed), (STOPPED, true));
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_run_that_fails_or_is_stopped_leaves_the_panel_and_says_why() {
    let rig = asking(json!({"request": "x"}));
    let mut h = rig.start();
    let (_, task) = started(&mut h);
    let failed = TaskStatus::Failed {
        message: "no model answered".to_owned(),
    };
    finish(&h, &task, failed, "");
    let (said, is_error) = result_of(&h.requests(2)[1], "c");
    assert!(is_error);
    assert_eq!(
        said,
        "The panel couldn't be arranged: the panel builder's run did not finish (failed: no \
         model answered).\nNo panel was made."
    );
    h.stop();

    let rig = asking(json!({"request": "x"}));
    let mut h = rig.start();
    let (_, task) = started(&mut h);
    h.rig.backend.started_task(&task);
    h.send(Command::StopTask(task.clone()));
    let backend = h.rig.backend.clone();
    wait_until("the run to be stopped", &mut || {
        backend
            .calls()
            .contains(&FakeBackendCall::Cancel(task.clone()))
    });
    finish(&h, &task, TaskStatus::Cancelled, "");
    let (said, is_error) = result_of(&h.requests(2)[1], "c");
    assert!(is_error);
    assert_eq!(
        said,
        "The panel couldn't be arranged: the panel builder was stopped before it answered.\nNo \
         panel was made."
    );
    h.stop();
}

/// Ask for a panel as a person does.
fn ask(h: &Harness, request: &str, panel: Option<&str>) {
    h.send(Command::Panel(PanelCommand::Build {
        request: request.to_owned(),
        panel: panel.map(str::to_owned),
    }));
}

#[test]
fn a_person_s_ask_runs_the_builder_with_no_turn_and_shows_the_panel() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![old_panel("shots", "Every shot.")],
        })
        .unwrap();
    let mut h = rig.start();
    // With no conversation open, or no words, nothing starts.
    ask(&h, "My shots", None);
    assert_eq!(h.notice(), NO_CONVERSATION);
    h.open();
    ask(&h, "  ", None);
    assert_eq!(h.notice(), NO_REQUEST);
    assert!(h.rig.backend.started().is_empty());

    ask(&h, "My shots", None);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(
        given(&request, PANELS),
        "shots: Board. Every shot. Not written as an arrangement."
    );
    // The id the answer chose is a panel's already: the new panel takes
    // the next one free, and the old panel is as it was.
    finish(&h, &task, TaskStatus::Succeeded, &shots("shots"));
    let built = h.next("the panel", &|e| {
        matches!(e, Event::Panel(PanelEvent::Built { .. }))
    });
    assert_eq!(
        built,
        Event::Panel(PanelEvent::Built {
            panel: "shots-2".to_owned()
        })
    );
    assert_eq!(listed(&h), ["shots", "shots-2"]);
    // The Project Agent took no turn over it.
    assert_eq!(h.rig.reasoner.request_count(), 0);

    // Changing a panel that was not written as an arrangement says so,
    // and what the panel is.
    ask(&h, "Add the picked shot", Some("shots"));
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(
        given(&request, REQUEST),
        "Add the picked shot\n\nThis replaces the panel \"shots\", which was not written as an \
         arrangement (`panels` says what it is). Arrange it anew."
    );
    assert_eq!(given(&request, CURRENT), "");
    assert_eq!(
        given(&request, PANELS),
        "shots-2: Shots. Every shot beside the one picked. Shows shot.\nshots: Board. Every \
         shot. Not written as an arrangement."
    );
    finish(&h, &task, TaskStatus::Succeeded, &shots("shots"));
    let built = h.next("the panel", &|e| {
        matches!(e, Event::Panel(PanelEvent::Built { .. }))
    });
    assert_eq!(
        built,
        Event::Panel(PanelEvent::Built {
            panel: "shots".to_owned()
        })
    );

    // A build that fits nothing twice is said where they asked, in full.
    ask(&h, "My scenes", Some("shots"));
    let first = h.task_started();
    finish(&h, &first, TaskStatus::Succeeded, &scenes());
    let second = h.task_started();
    finish(&h, &second, TaskStatus::Succeeded, &scenes());
    let notice = h.notice_message();
    assert!(
        notice.starts_with(
            "The panel you asked for (\"My scenes\") couldn't be arranged: its arrangement still \
             doesn't fit the project after two tries:\n- areas[0]: "
        ),
        "{notice}"
    );
    assert!(
        notice.ends_with("\nThe panel \"shots\" was left as it was."),
        "{notice}"
    );
    assert_eq!(h.rig.reasoner.request_count(), 0);
    h.stop();
}

#[test]
fn a_build_that_cannot_be_checked_or_started_again_says_so() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let mut h = rig.start();
    h.open();
    // The project's kinds can't be read when the answer comes back.
    ask(&h, "My shots", None);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    h.rig.store.fail.set("load_kinds");
    finish(&h, &task, TaskStatus::Succeeded, &shots("shots"));
    let notice = h.notice_message();
    assert!(
        notice.contains("couldn't be arranged: PolyWright couldn't read this project's kinds"),
        "{notice}"
    );
    // Nor when it is asked.
    ask(&h, "My shots", None);
    let refused = h.notice();
    assert!(
        refused.starts_with("PolyWright couldn't read this project's kinds"),
        "{refused}"
    );
    h.rig.store.fail.clear("load_kinds");

    // The workspace can't be saved: the panel is not kept.
    ask(&h, "My shots", None);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    h.rig.store.fail.set("save_workspace");
    finish(&h, &task, TaskStatus::Succeeded, &shots("shots"));
    let notice = h.notice_message();
    assert!(notice.contains("couldn't be arranged: "), "{notice}");
    h.rig.store.fail.clear("save_workspace");

    // The second try can't start: what was wrong is still said.
    ask(&h, "My scenes", None);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    h.rig.store.fail.set("save_task");
    finish(&h, &task, TaskStatus::Succeeded, &scenes());
    let notice = h.notice_message();
    assert!(
        notice.contains("its arrangement doesn't fit the project:\n- areas[0]: "),
        "{notice}"
    );
    assert!(
        notice.contains("and the panel builder couldn't be started again: "),
        "{notice}"
    );
    assert!(notice.ends_with("\nNo panel was made."), "{notice}");
    h.stop();
}

#[test]
fn a_long_request_is_cut_in_its_title_and_an_id_is_made_free() {
    let long = "a ".repeat(60);
    let build = PanelBuild::new(
        &format!("{long}\nsecond line"),
        Some(" ".to_owned()),
        Asker::User,
    );
    assert_eq!(build.panel, None);
    assert_eq!(build.title(), format!("Arrange {}...", "a ".repeat(30)));
    assert_eq!(build.left(), "No panel was made.");
    let short = PanelBuild::new(" Shots ", Some("shots".to_owned()), Asker::Call);
    assert_eq!(short.title(), "Arrange Shots");
    assert_eq!(short.left(), "The panel \"shots\" was left as it was.");

    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let views = vec![old_panel("shots", ""), old_panel("shots-2", "")];
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest { views })
        .unwrap();
    let unit = rig.unit();
    assert_eq!(unit.service.free_id("shots"), "shots-3");
    assert_eq!(unit.service.free_id("frames"), "frames");
}

/// Hold `text` to the snapshot `name`, or write it when asked to.
fn snapshot(name: &str, text: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/panel_build/snapshots")
        .join(name);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        kept, text,
        "{name} differs: rerun with UPDATE_SNAPSHOTS=1 when the change is meant"
    );
}

#[test]
fn every_region_the_builder_reads_for_a_sample_project() {
    // The story: three kinds, an agent that draws a shot's frame from
    // the characters, a command, a panel kept as an arrangement and one
    // that is not.
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    let mut command = item("command/build");
    command.fields.insert("title".to_owned(), json!("Build"));
    {
        use polywright_context::testing::Seed;
        rig.store.inner.save_item(&command).unwrap();
    }
    let unit = rig.unit();
    let cast: Arrangement = serde_json::from_value(json!({
        "id": "cast",
        "title": "Cast",
        "description": "Who is in the story",
        "areas": [{"list": "character"}, {"item": "character"}]
    }))
    .unwrap();
    unit.service
        .save_arrangement(&cast, ChangedBy::Agent, "made")
        .unwrap();
    let mut workspace = unit.service.store.load_workspace().unwrap();
    workspace
        .views
        .push(old_panel("board", "What is left to do"));
    unit.service.store.save_workspace(&workspace).unwrap();

    // The second try at a change to the cast panel fills every region.
    let build = PanelBuild::new(
        "Show each character's shots under the character.",
        Some("cast".to_owned()),
        Asker::Call,
    );
    let first = unit.service.builder_context(&build, None).unwrap();
    let again = (
        "id: cast\ntitle: Cast\nareas:\n  - list: character\n  - list: scene\n    of: character",
        "- areas[1]: there is no kind `scene`. The project's kinds: character, location, shot.",
    );
    let second = unit.service.builder_context(&build, Some(again)).unwrap();
    let region = |context: &[(String, String)], name: &str| -> String {
        let found = context.iter().find(|(region, _)| region == name);
        found.map(|(_, text)| text.clone()).unwrap_or_default()
    };
    let graph = polywright_agents::catalog().panel_builder.graph;
    let mut text = String::new();
    for name in FIXED {
        text.push_str(&format!("=== {name} ===\n{}\n\n", seeded(&graph, name)));
    }
    for name in OF_PROJECT {
        text.push_str(&format!(
            "=== {name} ===\n{}\n\n",
            region(&first, name).trim()
        ));
    }
    text.push_str("=== current (changing a panel) ===\n");
    text.push_str(&format!("{}\n\n", region(&first, CURRENT)));
    text.push_str("=== current (second try) ===\n");
    text.push_str(&format!("{}\n\n", region(&second, CURRENT)));
    text.push_str(&format!(
        "=== request ===\n{}\n\n",
        region(&second, REQUEST)
    ));
    text.push_str("=== problems (second try) ===\n");
    text.push_str(&format!("{}\n", region(&second, PROBLEMS)));
    snapshot("regions.txt", &text);
    // Only what the run changes differs between the tries.
    for name in OF_PROJECT {
        assert_eq!(region(&first, name), region(&second, name), "{name}");
    }
    assert_eq!(region(&first, PROBLEMS), "");
    assert_eq!(
        unit.service.counted_model().unwrap().kinds[0].items,
        Some(1)
    );
    // A project whose kinds can't be read gives the builder nothing.
    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.builder_context(&build, None).is_err());
}

#[test]
fn a_listed_panel_that_cannot_start_is_said_with_why() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let unit = rig.unit();
    let panels = [polywright_backend::tools::ProposedPanel {
        id: " board ".to_owned(),
        title: "Board".to_owned(),
        request: "Every shot by its location".to_owned(),
    }];
    unit.rig.store.fail.set("load_kinds");
    let home = polywright_core::ConversationId("conv_home".to_owned());
    let said = unit.service.build_listed(&home, &panels);
    assert!(
        said.starts_with(
            "These panels could not be started, and nothing was made of them:\n- Board \
             (board): PolyWright couldn't read this project's kinds"
        ),
        "{said}"
    );
    assert!(
        said.ends_with("each can be asked for again with set_panel and a `request`."),
        "{said}"
    );
    assert!(!said.contains("being arranged"), "{said}");
    assert!(unit.rig.backend.started().is_empty());
}
