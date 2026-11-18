//! The item writer's desk.

use polywright_context::stage::{Placement, StagedRun};
use polywright_core::TaskId;
use serde_json::json;

use crate::tests::kinds::*;
use crate::tests::support::*;

fn task() -> TaskId {
    TaskId("task_9".to_owned())
}

fn desk_of(unit: &Unit) -> Option<polywright_context::stage::RunDesk> {
    StagedRun::new(&unit.service.project.root, &task().0)
        .desk()
        .unwrap()
}

/// The item writer's own graph, as it ships.
fn graph(_: &Unit) -> serde_json::Value {
    let catalog = polywright_agents::catalog();
    let writer = catalog.specialist(polywright_agents::ITEM_WRITER_ID);
    writer.expect("the item writer ships").graph.clone()
}

fn unit() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.unit()
}

#[test]
fn the_item_writer_changes_what_its_task_names_and_makes_items_of_the_projects_kinds() {
    let unit = unit();
    let copy = std::path::Path::new("/copy");
    // Handed Mira to take from and the opening shot to change.
    let args = polywright_backend::tools::DispatchArgs {
        copy: vec!["character/mira".to_owned()],
        ..handing(polywright_agents::ITEM_WRITER_ID, &["shot/opening"], None)
    };
    let mut graph = graph(&unit);
    unit.service.writer_desk(&task(), &args, copy, &mut graph);
    let desk = desk_of(&unit).unwrap();
    assert_eq!(desk.agent, "item-writer");
    assert_eq!(desk.workspace.as_deref(), Some(copy));
    assert_eq!(desk.placement, Placement::Direct);
    // It may change the shot alone; Mira is read at her version.
    assert_eq!(
        desk.scope.mutate_items.iter().collect::<Vec<_>>(),
        ["shot/opening"]
    );
    assert!(desk.fed.contains_key("character/mira"));
    assert!(desk.fed.contains_key("shot/opening"));
    // It may make an item of any kind the project keeps.
    for kind in ["character", "shot", "location"] {
        assert!(desk.scope.create_kinds.contains(kind), "{kind}");
    }
    assert!(desk.scope.mutate_kinds.is_empty());
    // Its write stage keeps the tools it names, the copy among them, and
    // gets no other of the store's; its report stage gets none.
    assert_eq!(graph["mcp_servers"][0]["name"], crate::context_mcp::SERVER);
    let stages = graph["stages"].as_array().unwrap();
    let tools = |name: &str| {
        let stage = stages.iter().find(|stage| stage["name"] == name).unwrap();
        stage["tools"].as_array().unwrap().clone()
    };
    let write = tools("write");
    for given in [
        "items__propose_copy",
        "items__propose_create",
        "items__propose_set_field",
        "items__read_item",
    ] {
        assert!(write.contains(&json!(given)), "{given}");
    }
    for kept_back in ["items__propose_set_asset", "items__write_panel_spec"] {
        assert!(!write.contains(&json!(kept_back)), "{kept_back}");
    }
    assert_eq!(tools("report"), [json!("submit_output")]);
}

#[test]
fn with_no_item_named_what_it_makes_waits_for_review_and_a_target_is_its_to_change() {
    let unit = unit();
    let copy = std::path::Path::new("/copy");
    let from_copy = polywright_backend::tools::DispatchArgs {
        copy: vec!["character/mira".to_owned()],
        ..handing(polywright_agents::ITEM_WRITER_ID, &[], None)
    };
    let mut made = graph(&unit);
    unit.service
        .writer_desk(&task(), &from_copy, copy, &mut made);
    let desk = desk_of(&unit).unwrap();
    assert_eq!(desk.placement, Placement::Review);
    assert!(desk.scope.mutate_items.is_empty(), "what it copies is read");
    // The item its output fills is its to change, and so is one it copies
    // from when the task names it as what it works on too.
    let filled = polywright_backend::tools::DispatchArgs {
        copy: vec!["shot/opening".to_owned()],
        ..handing(polywright_agents::ITEM_WRITER_ID, &[], Some("shot/opening"))
    };
    let mut made = graph(&unit);
    unit.service.writer_desk(&task(), &filled, copy, &mut made);
    let desk = desk_of(&unit).unwrap();
    assert_eq!(desk.placement, Placement::Direct);
    assert!(desk.scope.mutate_items.contains("shot/opening"));
}

#[test]
fn a_desk_that_cant_be_written_is_only_logged() {
    let unit = unit();
    let staged = polywright_context::stage::staged_dir(&unit.service.project.root);
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, "in the way").unwrap();
    let args = handing(polywright_agents::ITEM_WRITER_ID, &["shot/opening"], None);
    let mut made = graph(&unit);
    unit.service
        .writer_desk(&task(), &args, std::path::Path::new("/c"), &mut made);
    assert!(made.get("mcp_servers").is_none());
}

#[test]
fn a_dispatch_of_the_item_writer_is_launched_with_what_it_copies_and_the_tools_to_place_it() {
    use polywright_backend::tools::DISPATCH_SPECIALIST;
    let args = json!({
        "specialist": polywright_agents::ITEM_WRITER_ID,
        "title": "Make a shot of Mira",
        "task": "Make a new shot from Mira: her name is its title.",
        "copy": ["character/mira"],
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(polywright_core::settings::UserSettings {
        autonomy: polywright_core::decision::AutonomyLevel::Autonomous,
        ..polywright_core::settings::UserSettings::default()
    });
    with_story(&rig);
    // The rig's own specialists are stand-ins: the item writer is the one
    // that ships, whose graph names its tools and inputs.
    let mut rig = rig;
    let shipped = polywright_agents::catalog();
    let writer = shipped.specialist(polywright_agents::ITEM_WRITER_ID);
    rig.catalog
        .specialists
        .push(writer.expect("the item writer ships").clone());
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make a shot of Mira");
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    // Mira is described as what to take from, and her sheet attached.
    let sent = |name: &str| {
        let found = request.context.iter().find(|(input, _)| input == name);
        found.map(|(_, text)| text.clone())
    };
    let names: Vec<&str> = request
        .context
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(names.contains(&crate::copied::COPIED), "{names:?}");
    let copied = sent(crate::copied::COPIED).unwrap();
    assert!(copied.contains("- character/mira"), "{copied}");
    assert_eq!(
        sent(crate::items::ITEMS),
        None,
        "it names no item to change"
    );
    assert_eq!(request.attachments.len(), 1);
    // Its graph proposes through the context tools, on a desk of its own:
    // nothing named to change, so what it makes waits for review.
    assert_eq!(
        request.graph["mcp_servers"][0]["name"],
        crate::context_mcp::SERVER
    );
    let desk = StagedRun::new(&h.rig.project.root, &task.0)
        .desk()
        .unwrap()
        .unwrap();
    assert_eq!(desk.agent, polywright_agents::ITEM_WRITER_ID);
    assert_eq!(desk.placement, Placement::Review);
    assert!(desk.scope.create_kinds.contains("shot"));
    assert!(desk.fed.contains_key("character/mira"));
    // The graph it ships with declares every input it is sent, as Leviath
    // requires before it starts.
    assert_eq!(polywright_leviath::spawn_inputs(&request).err(), None);
    h.stop();
}
