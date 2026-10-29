use polywright_context::bound::ConstantBinding;
use polywright_context::item::ItemKey;
use polywright_core::worker::{ModelSnapshot, PanelCommand, PanelEvent};
use polywright_testkit::wait_until;

use super::*;
use crate::resolve::model::tests::disk_unit;
use crate::tests::support::{Rig, Unit};

#[test]
fn a_cards_options_bind_ask_or_unbind() {
    let broken = BrokenBinding {
        item: "character/frog".into(),
        field: "speed".into(),
        name: "MOVE_SPEED".into(),
        path: "scripts/player.gd".into(),
        why: "is no longer in scripts/player.gd".into(),
        candidates: vec!["scripts/a.gd".into()],
    };
    let card = card(&broken);
    assert_eq!(card.id, "binding:character/frog#speed");
    assert_eq!(
        card.title,
        "speed's constant MOVE_SPEED is no longer in scripts/player.gd"
    );
    let choices: Vec<&str> = card.options.iter().map(|o| o.choice.as_str()).collect();
    assert_eq!(choices, ["use:scripts/a.gd", AGENT, UNBIND]);
}

/// The hero, its title bound to `TITLE` in `scripts/hero.gd`, which
/// defines no `TITLE`: two other files each define it once.
fn broken_unit() -> Unit {
    let unit = disk_unit(Rig::new(Vec::new()));
    let root = unit.rig.project.root.clone();
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::write(root.join("scripts/hero.gd"), "# moved\n").unwrap();
    for file in ["scripts/a.gd", "scripts/b.gd"] {
        std::fs::write(root.join(file), "const TITLE = \"Hero\"\n").unwrap();
    }
    let model = unit.service.model();
    let mut hero = hero(&unit);
    hero.constants = vec![ConstantBinding {
        field: "title".into(),
        path: panel_spec::path::ProjectPath::new("scripts/hero.gd").unwrap(),
        name: "TITLE".into(),
    }];
    model
        .apply_record(hero, Actor::User, Origin::System, None)
        .unwrap();
    unit
}

/// The hero now.
fn hero(unit: &Unit) -> polywright_context::item::ItemRecord {
    let key = ItemKey::parse("sprite/hero").unwrap();
    unit.service
        .model()
        .backend()
        .load_item(&key)
        .unwrap()
        .unwrap()
}

/// The last model snapshot sent.
fn last_model(unit: &Unit) -> Option<Arc<ModelSnapshot>> {
    unit.link
        .drain()
        .into_iter()
        .rev()
        .find_map(|event| match event {
            Event::Panel(PanelEvent::Model(model)) => Some(model),
            _ => None,
        })
}

/// The notices sent.
fn notices(unit: &Unit) -> Vec<String> {
    let events = unit.link.drain().into_iter();
    let found = events.filter_map(|event| match event {
        Event::Notice { text, .. } => Some(text),
        _ => None,
    });
    found.collect()
}

const ID: &str = "binding:sprite/hero#title";

#[test]
fn a_broken_binding_is_carded_on_its_item_and_bound_where_the_user_picks() {
    let unit = broken_unit();
    let service = &unit.service;
    service.files_checked(service.model().check_files());
    let model = last_model(&unit).expect("the card is sent");
    let card = model.conflicts.iter().find(|card| card.id == ID).unwrap();
    assert_eq!(card.item, "sprite/hero");
    let choices: Vec<&str> = card.options.iter().map(|o| o.choice.as_str()).collect();
    assert_eq!(
        choices,
        ["use:scripts/a.gd", "use:scripts/b.gd", AGENT, UNBIND]
    );
    // Settled from the card, through the host.
    service.panel(PanelCommand::Settle {
        conflict: ID.to_owned(),
        choice: "use:scripts/b.gd".to_owned(),
    });
    wait_until("rebound", &mut || {
        hero(&unit).constants[0].path.as_str() == "scripts/b.gd"
            && service.model().broken_bindings().is_empty()
    });
    // A card that is gone is passed over.
    service.settle_binding(ID, UNBIND);
    assert_eq!(hero(&unit).constants.len(), 1);
}

#[test]
fn a_broken_binding_is_unbound_or_handed_to_the_project_agent() {
    let unit = broken_unit();
    let service = &unit.service;
    service.model().check_files();
    // No such choice, a file that doesn't define it, and no conversation
    // to ask in: each says why, and the card stays.
    for choice in ["guess", "use:scripts/hero.gd", AGENT] {
        service.settle_binding(ID, choice);
        assert_eq!(notices(&unit).len(), 1, "{choice}");
    }
    assert_eq!(service.binding_cards().len(), 1);
    service.open_conversation();
    service.settle_binding(ID, AGENT);
    wait_until("the turn", &mut || unit.rig.reasoner.request_count() > 0);
    let text = format!("{:?}", unit.rig.reasoner.requests()[0].history);
    assert!(text.contains("scripts/a.gd, scripts/b.gd"), "{text}");
    // With no file left that defines it, the agent is told so.
    let root = unit.rig.project.root.clone();
    for file in ["scripts/a.gd", "scripts/b.gd"] {
        std::fs::remove_file(root.join(file)).unwrap();
    }
    service.model().check_files();
    service.settle_binding(ID, AGENT);
    wait_until("the second turn", &mut || {
        let requests = unit.rig.reasoner.requests();
        requests
            .iter()
            .any(|request| format!("{:?}", request.history).contains("No file of the project"))
    });
    service.settle_binding(ID, UNBIND);
    assert!(hero(&unit).constants.is_empty());
    assert!(service.binding_cards().is_empty());
}
