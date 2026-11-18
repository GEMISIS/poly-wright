//! The panel host end to end, on the service: a Brand Assets spec over a
//! runtime kind and two items is listed and checked, its bindings resolve,
//! a field edit from the panel lands through the store and the change bus
//! pushes the slices it touched, and its view state reaches the session
//! file.

use polywright_core::clock::Timestamp;
use std::time::Duration;

use panel_spec::slice::{ModelSlice, Mutation, ViewState};
use panel_spec::{Binding, ErrorCode, ItemRef, Source};
use polywright_context::Envelope;
use polywright_core::panel::PanelStorage;
use polywright_core::store::StateStore;
use polywright_core::worker::{
    Event, HostedPanel, InvokeAsk, PanelCommand, PanelEvent, SliceRequest, slice_key,
};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_testkit::wait_until;
use serde_json::{Map, Value, json};

use super::*;
use crate::tests::support::{Rig, Unit, png};

/// The owner's Brand Assets panel, master-detail.
pub(crate) const BRAND_ASSETS: &str = "\
panel_id: brand-assets
title: Brand Assets
layout:
  split: { direction: horizontal, ratio: 0.4, a: assets, b: details }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
";

/// A user's change, from the panel.
fn user(mutation: Mutation) -> Envelope {
    let origin = Origin::Panel {
        id: "setup".to_owned(),
    };
    Envelope::new(mutation, Actor::User, origin)
}

/// The fields `value` holds.
fn fields(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// A unit with the `brand_asset` kind, two of them, and the Brand Assets
/// panel in its workspace.
pub(crate) fn brand_unit() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    let model = unit.service.model();
    let kind = Mutation::RegisterType {
        kind: "brand_asset".to_owned(),
        definition: json!({
            "name": "Brand asset",
            "fields": {"type": "object", "properties": {
                "title": {"type": "string"}, "rights_notes": {"type": "string"},
            }},
        }),
    };
    model.apply(user(kind)).unwrap();
    for (id, title) in [("shore", "Honolulu shoreline"), ("logo", "Logo")] {
        let create = Mutation::CreateItem {
            kind: "brand_asset".to_owned(),
            id: Some(id.to_owned()),
            fields: fields(json!({"title": title})),
        };
        model.apply(user(create)).unwrap();
    }
    let doc: Value = panel_spec::from_yaml(BRAND_ASSETS).unwrap();
    let view = ViewSpec {
        id: "brand-assets".to_owned(),
        title: "Brand Assets".to_owned(),
        description: String::new(),
        doc,
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    };
    let workspace = WorkspaceManifest { views: vec![view] };
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
    unit
}

/// Every event until `found` picks one out of them.
pub(crate) fn wait_for<T>(unit: &Unit, what: &str, found: impl Fn(&Event) -> Option<T>) -> T {
    let mut got = None;
    wait_until(what, &mut || {
        got = unit.link.drain().iter().find_map(&found);
        got.is_some()
    });
    got.unwrap()
}

/// The panels listed.
fn listed(event: &Event) -> Option<Vec<HostedPanel>> {
    match event {
        Event::Panel(PanelEvent::Listed(panels)) => Some(panels.clone()),
        _ => None,
    }
}

/// The slices sent for `panel`.
fn slices(event: &Event) -> Option<Vec<(String, ModelSlice)>> {
    match event {
        Event::Panel(PanelEvent::Slices { slices, .. }) => Some(slices.clone()),
        _ => None,
    }
}

/// The request for `binding` with `state`.
fn request(binding: Binding, state: &ViewState) -> SliceRequest {
    SliceRequest {
        key: slice_key(&binding, state),
        state: polywright_core::worker::selections_for(&binding, state),
        binding,
    }
}

/// The table's binding and the details' binding.
fn bindings() -> (Binding, Binding) {
    let table = Binding::new(Source::Items {
        kind: "brand_asset".to_owned(),
        filter: Map::new(),
    });
    let details = Binding::new(Source::Item(ItemRef::parse("$asset")));
    (table, details)
}

#[test]
fn a_brand_assets_panel_lists_resolves_edits_and_refreshes() {
    let unit = brand_unit();
    let service = &unit.service;
    service.start_panels();
    let (mut panels, mut model) = (None, None);
    wait_until("the panels and the model", &mut || {
        for event in unit.link.drain() {
            match event {
                Event::Panel(PanelEvent::Listed(listed)) => panels = Some(listed),
                Event::Panel(PanelEvent::Model(snapshot)) => model = Some(snapshot),
                _ => {}
            }
        }
        panels.is_some() && model.is_some()
    });
    let (panels, model) = (panels.unwrap(), model.unwrap());
    assert_eq!(panels.len(), 1);
    let panel = &panels[0];
    assert!(panel.spec.is_some(), "{:?}", panel.errors);
    assert_eq!(panel.errors, [], "the spec checks");
    assert_eq!(panel.saved, None);
    // The model snapshot names the kind.
    assert!(model.kinds.contains_key("brand_asset"));
    let empty = serde_json::Map::new();
    assert_eq!(model.pickable.picks("brand_asset", &empty).len(), 2);

    // The table and the details resolve.
    let (table, details) = bindings();
    let mut state = ViewState::default();
    state.select("asset", vec!["brand_asset/shore".to_owned()]);
    let asked = vec![request(table, &state), request(details.clone(), &state)];
    service.panel(PanelCommand::Resolve {
        panel: "brand-assets".to_owned(),
        requests: asked,
    });
    let got = wait_for(&unit, "the slices", slices);
    let ModelSlice::Collection { items } = &got[0].1 else {
        panic!("{:?}", got[0].1)
    };
    assert_eq!(items.len(), 2);
    let ModelSlice::Item { item } = &got[1].1 else {
        panic!("{:?}", got[1].1)
    };
    assert_eq!(item.fields["title"], "Honolulu shoreline");
    // A person's Refresh answers as Resolve does.
    service.panel(PanelCommand::Refresh {
        panel: "brand-assets".to_owned(),
        requests: vec![request(details.clone(), &state)],
    });
    let again = wait_for(&unit, "the refreshed slices", slices);
    assert_eq!(again.len(), 1);

    // A field edit from the panel lands, and the slices it touched come
    // again on their own.
    service.panel(PanelCommand::Submit {
        panel: "brand-assets".to_owned(),
        component: "details".to_owned(),
        pack: "ctl.field_edit".to_owned(),
        mutations: vec![Mutation::SetField {
            item: "brand_asset/shore".to_owned(),
            path: "/rights_notes".to_owned(),
            value: json!("CC-BY"),
        }],
    });
    let pushed = wait_for(&unit, "the refreshed details", |event| {
        slices(event)?
            .into_iter()
            .find_map(|(key, slice)| match slice {
                ModelSlice::Item { item } if item.fields.get("rights_notes").is_some() => Some(key),
                _ => None,
            })
    });
    assert_eq!(pushed, slice_key(&details, &state));
    let record = service
        .model()
        .backend()
        .load_item(&polywright_context::item::ItemKey::parse("brand_asset/shore").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(record.fields["rights_notes"], "CC-BY");

    // The view state goes to the session file once it settles.
    service.panel(PanelCommand::SaveViewState {
        panel: "brand-assets".to_owned(),
        state: state.clone(),
    });
    let file = service.session_file("brand-assets").unwrap();
    assert!(file.ends_with(".polywright/local/session/brand-assets.json"));
    wait_until("the session file", &mut || file.exists());
    let saved: ViewState = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved, state);
    service.sync_panels();
    // Listed again only when something changed: the saved state did.
    let again = wait_for(&unit, "the panels again", listed);
    assert_eq!(again[0].saved, Some(state));
    service.stop_panels();
}

#[test]
fn a_copy_into_a_new_item_is_announced_like_a_creation_and_what_it_left_out_is_noted() {
    let unit = brand_unit();
    let service = &unit.service;
    service.start_panels();
    wait_for(&unit, "the panels", listed);
    let copy = |onto: Option<&str>, fields: Option<Vec<String>>| Mutation::CopyItem {
        from: "brand_asset/logo".to_owned(),
        onto: onto.map(str::to_owned),
        kind: None,
        id: None,
        fields,
        parts: None,
        links: None,
        map: panel_spec::slice::CopyMap::default(),
        set: serde_json::Map::new(),
    };
    service.panel(PanelCommand::Submit {
        panel: "brand-assets".to_owned(),
        component: "header".to_owned(),
        pack: "ctl.copy".to_owned(),
        mutations: vec![
            copy(None, None),
            copy(Some("brand_asset/shore"), Some(vec!["mood".to_owned()])),
        ],
    });
    let (mut created, mut noted) = (Vec::new(), None);
    wait_until("the copy and its note", &mut || {
        for event in unit.link.drain() {
            match event {
                Event::Panel(PanelEvent::Created { kind, key, .. }) => created.push((kind, key)),
                Event::Panel(PanelEvent::Noted { notes, .. }) => noted = Some(notes),
                Event::Panel(PanelEvent::Refused { errors, .. }) => panic!("{errors:?}"),
                _ => {}
            }
        }
        !created.is_empty() && noted.is_some()
    });
    // Only the copy into a new item made one to select.
    assert_eq!(
        created,
        [("brand_asset".to_owned(), "brand_asset/logo-copy".to_owned())]
    );
    let notes = noted.unwrap();
    assert_eq!(notes.len(), 1);
    assert!(!notes[0].is_error());
    assert_eq!(
        notes[0].message,
        "brand_asset/logo was copied without its field mood: brand_asset/logo has no field \
         \"mood\""
    );
    assert_eq!(notes[0].at.pack.as_deref(), Some("ctl.copy"));
    let made = service
        .store
        .load_item(&polywright_core::item::ItemKey::parse("brand_asset/logo-copy").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(made.fields["title"], "Logo copy");
    service.stop_panels();
}

#[test]
fn refusals_creations_and_gestures_with_nowhere_to_go_come_back_to_the_panel() {
    let unit = brand_unit();
    let service = &unit.service;
    service.start_panels();
    wait_for(&unit, "the panels", listed);
    let panel = || "brand-assets".to_owned();
    service.panel(PanelCommand::Submit {
        panel: panel(),
        component: "details".to_owned(),
        pack: "ctl.field_edit".to_owned(),
        mutations: vec![
            Mutation::SetField {
                item: "brand_asset/missing".to_owned(),
                path: "/title".to_owned(),
                value: json!("x"),
            },
            Mutation::CreateItem {
                kind: "brand_asset".to_owned(),
                id: None,
                fields: fields(json!({"title": "Logo"})),
            },
        ],
    });
    let (mut refused, mut created) = (None, None);
    wait_until("the refusal and the creation", &mut || {
        for event in unit.link.drain() {
            match event {
                Event::Panel(PanelEvent::Refused { errors, .. }) => refused = Some(errors),
                Event::Panel(PanelEvent::Created { kind, key, .. }) => created = Some((kind, key)),
                _ => {}
            }
        }
        refused.is_some() && created.is_some()
    });
    let errors = refused.unwrap();
    assert_eq!(errors[0].at.component.as_deref(), Some("details"));
    assert_eq!(errors[0].at.pack.as_deref(), Some("ctl.field_edit"));
    let (kind, key) = created.unwrap();
    assert_eq!(kind, "brand_asset");
    assert!(key.starts_with("brand_asset/"), "{key}");

    // An agent button with no conversation open says why.
    let ask = InvokeAsk {
        agent: "coder".to_owned(),
        prompt: "Make it".to_owned(),
        items: vec!["brand_asset/shore".to_owned()],
        region: None,
        halo: None,
        ..InvokeAsk::default()
    };
    service.panel(PanelCommand::Invoke {
        panel: panel(),
        ask,
    });
    let why = wait_for(&unit, "the invoke refusal", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors[0].message.clone()),
        _ => None,
    });
    assert_eq!(why, dispatch::NO_CONVERSATION);

    // A picture of an item with no part, and of one that isn't there.
    service.panel(PanelCommand::LoadPicture {
        panel: panel(),
        item: "brand_asset/shore".to_owned(),
        slot: "content".to_owned(),
        sha256: None,
    });
    let picture = wait_for(&unit, "the picture", |event| match event {
        Event::Panel(PanelEvent::Picture { picture, .. }) => Some(picture.clone()),
        _ => None,
    });
    assert!(picture.unwrap_err().contains("has no content"));
    for item in ["brand_asset/gone", "not a key"] {
        service.panel(PanelCommand::LoadPicture {
            panel: panel(),
            item: item.to_owned(),
            slot: "content".to_owned(),
            sha256: None,
        });
        let picture = wait_for(&unit, "the missing picture", |event| match event {
            Event::Panel(PanelEvent::Picture { picture, .. }) => Some(picture.clone()),
            _ => None,
        });
        assert!(picture.is_err());
    }

    // Ask to fix with no conversation open is refused.
    service.panel(PanelCommand::AskFix {
        panel: panel(),
        errors: errors.clone(),
    });
    wait_for(&unit, "the fix refusal", |event| match event {
        Event::Refused { message, .. } if message.contains("Open a conversation") => Some(()),
        _ => None,
    });
    assert_eq!(service.panel_title("brand-assets"), "Brand Assets");
    assert_eq!(service.panel_title("unknown"), "unknown");
    service.stop_panels();
    // Once stopped, the host doesn't start again.
    service.start_panels();
}

#[test]
fn ask_to_fix_reaches_the_project_agent_with_the_errors() {
    let unit = brand_unit();
    let service = &unit.service;
    service.open_conversation();
    let error =
        PanelError::new(ErrorCode::UnknownComponent, "no view.tabel").suggest(["view.table"]);
    service.panel(PanelCommand::AskFix {
        panel: "brand-assets".to_owned(),
        errors: vec![error],
    });
    wait_until("the turn", &mut || unit.rig.reasoner.request_count() > 0);
    let request = &unit.rig.reasoner.requests()[0];
    let text = format!("{:?}", request.history);
    assert!(text.contains("brand-assets.yaml"), "{text}");
    assert!(text.contains("view.table"), "{text}");
}

#[test]
fn files_seen_on_disk_reach_the_store_and_the_workspace() {
    let unit = brand_unit();
    let service = &unit.service;
    service.start_panels();
    wait_for(&unit, "the panels", listed);
    let seen = Seen {
        panels: ["brand-assets".to_owned()].into(),
        workspace: true,
        records: vec![".polywright/items/brand_asset/shore.yaml".into()],
        ..Seen::default()
    };
    // The workspace is as last shown, so nothing new is sent for it.
    service.panel_files_seen(seen.clone());
    service.emit(Event::Workspace(
        unit.rig.store.inner.load_workspace().unwrap(),
    ));
    // A workspace the UI wasn't shown is sent.
    let mut changed = unit.rig.store.inner.load_workspace().unwrap();
    changed.views[0].title = "Brands".to_owned();
    unit.rig.store.inner.save_workspace(&changed).unwrap();
    service.panel_files_seen(seen);
    // The panels are listed again on a job of their own, which may get
    // there before the workspace is sent: both are gathered together.
    let (mut sent, mut renamed) = (false, false);
    wait_until("the workspace and the panels renamed", &mut || {
        for event in unit.link.drain() {
            let brands = |title: &str| title == "Brands";
            sent |= matches!(&event, Event::Workspace(w)
                if w.views.first().is_some_and(|view| brands(&view.title)));
            renamed |= listed(&event)
                .is_some_and(|panels| panels.first().is_some_and(|panel| brands(&panel.title)));
        }
        sent && renamed
    });
    // A workspace that can't be read is passed over.
    unit.rig.store.fail.set("load_workspace");
    service.panel_files_seen(Seen {
        workspace: true,
        ..Seen::default()
    });
    service.sync_panels();
    service.stop_panels();
    std::thread::sleep(Duration::from_millis(50));
}

#[test]
fn a_panel_whose_spec_fails_says_why() {
    let unit = Rig::new(Vec::new()).unit();
    let broken = ViewSpec {
        id: "broken".to_owned(),
        title: "Broken".to_owned(),
        description: String::new(),
        doc: Value::Null,
        accepted: true,
        storage: PanelStorage::Committed,
        error: Some("not a panel file: EOF".to_owned()),
    };
    let unparsed = ViewSpec {
        id: "rough".to_owned(),
        error: None,
        doc: json!({"panel_id": "rough", "title": "Rough", "pipeui": 1}),
        ..broken.clone()
    };
    let unknown = ViewSpec {
        id: "unknown".to_owned(),
        error: None,
        doc: json!({"panel_id": "unknown", "title": "U", "layout": "main",
                    "components": [{"slot": "main", "component": "view.tabel"}]}),
        ..broken.clone()
    };
    let workspace = WorkspaceManifest {
        views: vec![broken, unparsed, unknown],
    };
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
    unit.service.sync_panels();
    let panels = wait_for(&unit, "the panels", listed);
    assert_eq!(panels[0].errors[0].code, ErrorCode::ParseError);
    assert_eq!(panels[0].errors[0].at.panel.as_deref(), Some("broken"));
    assert!(panels[1].spec.is_none());
    assert_eq!(panels[1].errors[0].at.panel.as_deref(), Some("rough"));
    assert!(panels[2].spec.is_some());
    assert_eq!(panels[2].errors[0].code, ErrorCode::UnknownComponent);
    assert!(panels.iter().all(HostedPanel::failed));
}

// ── Agent buttons, pictures, runs and moves ────────────────────────────────

/// The Brand Assets ask of `agent`, on the shoreline, about a rectangle.
fn ask_of(agent: &str, items: &[&str]) -> InvokeAsk {
    InvokeAsk {
        agent: agent.to_owned(),
        prompt: "Bluer".to_owned(),
        items: items.iter().map(|key| (*key).to_owned()).collect(),
        slot: None,
        only: false,
        region: Some(panel_spec::slice::Region::Rect {
            x: 1.0,
            y: 1.0,
            w: 4.0,
            h: 4.0,
        }),
        halo: Some(0.1),
        ..InvokeAsk::default()
    }
}

#[test]
fn an_agent_button_starts_its_agent_once_on_the_selection() {
    let unit = brand_unit();
    let service = &unit.service;
    service.open_conversation();
    let ask = ask_of("coder", &["brand_asset/shore"]);
    service.panel(PanelCommand::Invoke {
        panel: "brand-assets".to_owned(),
        ask: ask.clone(),
    });
    wait_until("the task", &mut || !unit.rig.backend.started().is_empty());
    let request = &unit.rig.backend.started()[0];
    let selection = request
        .context
        .iter()
        .find(|(name, _)| name == dispatch::SELECTION)
        .expect("the selection goes with it");
    assert!(selection.1.contains("rect"), "{}", selection.1);
    // A second press while it goes starts nothing, and says so.
    service.panel(PanelCommand::Invoke {
        panel: "brand-assets".to_owned(),
        ask,
    });
    wait_for(&unit, "the note", |event| match event {
        Event::Notice { text, .. } if text.contains("already working") => Some(()),
        _ => None,
    });
    assert_eq!(unit.rig.backend.started().len(), 1);
    // Two items are said as two.
    let both = ask_of("coder", &["brand_asset/shore", "brand_asset/logo"]);
    assert!(matches!(
        service.invoke_once("brand-assets", "Brand", &both),
        Ok(Dispatched::Started(_, title)) if title.ends_with("2 items")
    ));
    // An item that isn't there is refused before anything starts.
    let missing = ask_of("coder", &["brand_asset/none"]);
    assert!(
        service
            .invoke_once("brand-assets", "Brand", &missing)
            .is_err()
    );
}

#[test]
fn a_fixed_context_button_starts_once_on_its_one_item_and_shows_it_going() {
    let unit = brand_unit();
    let service = &unit.service;
    service.open_conversation();
    let fixed = InvokeAsk {
        agent: "coder".to_owned(),
        prompt: "Redo it".to_owned(),
        items: vec!["brand_asset/shore".to_owned()],
        only: true,
        ..InvokeAsk::default()
    };
    // A double click: two presses at once start one task.
    for _ in 0..2 {
        service.panel(PanelCommand::Invoke {
            panel: "brand-assets".to_owned(),
            ask: fixed.clone(),
        });
    }
    let mut seen: Vec<Event> = Vec::new();
    wait_until("the task going and the second press's note", &mut || {
        seen.extend(unit.link.drain());
        let noted = seen.iter().any(
            |event| matches!(event, Event::Notice { text, .. } if text.contains("already working")),
        );
        let going = seen.iter().any(|event| {
            matches!(event, Event::Panel(PanelEvent::Actions { actions, .. }) if !actions.is_empty())
        });
        noted && going
    });
    let going = seen
        .iter()
        .find_map(|event| match event {
            Event::Panel(PanelEvent::Actions { panel, actions }) if panel == "brand-assets" => {
                actions.first().cloned()
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(going.key, fixed.key());
    assert_eq!(going.state, panel_spec::ActionState::Running);
    assert_eq!(going.title, "coder on brand_asset/shore");
    let started = unit.rig.backend.wait_started(1);
    assert_eq!(started.len(), 1, "a double click starts one");
    // With no slot, the item is what it works from, not a fence.
    let scoped = started[0]
        .context
        .iter()
        .any(|(name, _)| name == crate::feed::SCOPE);
    assert!(!scoped);
    assert!(
        started[0]
            .instructions
            .contains("Work from brand_asset/shore"),
        "{}",
        started[0].instructions
    );
    assert!(started[0].instructions.contains("Redo it"));
    // With a slot, an agent that makes the kind remakes that part only:
    // the scope says so.
    let maker = polywright_core::specialist::ProjectSpecialist {
        produces: vec![polywright_core::kind::KindRef {
            kind: polywright_core::kind::KindId::new("brand_asset").unwrap(),
            slot: None,
        }],
        ..crate::tests::routing::mine("brand-maker", Vec::new(), false)
    };
    unit.rig.store.inner.save_specialist(&maker).unwrap();
    let part = InvokeAsk {
        agent: "brand-maker".to_owned(),
        slot: Some("content".to_owned()),
        ..fixed.clone()
    };
    service.panel(PanelCommand::Invoke {
        panel: "brand-assets".to_owned(),
        ask: part,
    });
    let backend = &unit.rig.backend;
    wait_until("the part's task to start", &mut || {
        backend.started().len() == 2
    });
    let scope = backend.started()[1]
        .context
        .iter()
        .find(|(name, _)| name == crate::feed::SCOPE)
        .map(|(_, scope)| scope.clone())
        .expect("the scope goes with it");
    assert!(
        scope.contains("Change only brand_asset/shore's content"),
        "{scope}"
    );
    // Another context goes on its own.
    let logo = InvokeAsk {
        items: vec!["brand_asset/logo".to_owned()],
        ..fixed.clone()
    };
    assert!(matches!(
        service.invoke_once("brand-assets", "Brand", &logo),
        Ok(Dispatched::Started(_, title)) if title == "coder on brand_asset/logo"
    ));
    // Stop beside the frog's button stops its task.
    service.panel(PanelCommand::Stop {
        panel: "brand-assets".to_owned(),
        action: fixed.key(),
    });
    wait_until("the task stopping", &mut || {
        service.state().tasks.values().any(|live| live.stopping)
    });
}

#[test]
fn a_button_that_adds_a_picture_asks_for_one_more_than_the_part_holds() {
    use polywright_core::kind::pieces::PiecesAsk;
    let add = InvokeAsk {
        pieces: PiecesAsk::Add,
        ..InvokeAsk::default()
    };
    // Live run 7: "Request variant" on six tiles would have redrawn all six.
    assert_eq!(dispatch::pieces_asked(&add, Some(6)), (Some(7), true));
    let missing = InvokeAsk {
        pieces: PiecesAsk::Missing,
        ..InvokeAsk::default()
    };
    assert_eq!(dispatch::pieces_asked(&missing, Some(6)), (None, true));
    assert_eq!(
        dispatch::pieces_asked(&InvokeAsk::default(), Some(6)),
        (None, false)
    );
    // A button that fills no one part asks for neither.
    assert_eq!(dispatch::pieces_asked(&add, None), (None, false));
    // Pressed on a part, the part's files are counted and the task starts.
    let unit = brand_unit();
    let service = &unit.service;
    service.open_conversation();
    let maker = polywright_core::specialist::ProjectSpecialist {
        produces: vec![polywright_core::kind::KindRef {
            kind: polywright_core::kind::KindId::new("brand_asset").unwrap(),
            slot: None,
        }],
        ..crate::tests::routing::mine("brand-maker", Vec::new(), false)
    };
    unit.rig.store.inner.save_specialist(&maker).unwrap();
    // The shore keeps one picture in the part, and another file elsewhere.
    {
        use polywright_context::testing::Seed;
        let key = polywright_core::item::ItemKey::parse("brand_asset/shore").unwrap();
        let mut shore = service.item(&key).unwrap().unwrap();
        for (slot, path) in [("content", "art/shore.png"), ("notes", "art/shore.txt")] {
            let file = crate::tests::kinds::part(slot, path, "image/png", path.as_bytes());
            shore.parts.push(file);
        }
        service.store.save_item(&shore).unwrap();
    }
    let variant = InvokeAsk {
        agent: "brand-maker".to_owned(),
        prompt: "One more".to_owned(),
        items: vec!["brand_asset/shore".to_owned()],
        slot: Some("content".to_owned()),
        only: true,
        pieces: PiecesAsk::Add,
        ..InvokeAsk::default()
    };
    assert!(matches!(
        service.invoke_once("brand-assets", "Brand", &variant),
        Ok(Dispatched::Started(..))
    ));
}

#[test]
fn a_project_agent_starts_from_a_button_or_waits_for_its_model() {
    let unit = brand_unit();
    let store = &unit.rig.store.inner;
    store
        .save_specialist(&crate::tests::routing::mine("helper", Vec::new(), true))
        .unwrap();
    let mut mesh =
        crate::tests::routing::mine("mesh-checker", vec![crate::tests::routing::obj()], true);
    for stage in mesh.graph["stages"].as_array_mut().into_iter().flatten() {
        stage["model"]["models"] = json!([{"provider": "acme", "model": "mesh-1"}]);
    }
    mesh.graph["stages"][0]["layout"]["regions"] =
        json!([{"name": "meshes", "accepts": ["model/stl"]}]);
    store.save_specialist(&mesh).unwrap();
    let service = &unit.service;
    service.open_conversation();
    let ask = ask_of("helper", &["brand_asset/shore"]);
    assert!(matches!(
        service.invoke_once("brand-assets", "Brand", &ask),
        Ok(Dispatched::Started(..))
    ));
    let held = service.invoke_once("brand-assets", "Brand", &ask_of("mesh-checker", &[]));
    assert!(
        held.unwrap_err()
            .said
            .starts_with("No model you set up handles")
    );
    // An agent whose kinds can't be read can't be readied.
    unit.rig.store.fail.set("load_kinds");
    assert!(
        service
            .invoke_once("brand-assets", "Brand", &ask_of("helper", &[]))
            .is_err()
    );
    unit.rig.store.fail.clear("load_kinds");
    // With no project state, nothing starts.
    let bare = Rig::new(Vec::new()).without_state().unit();
    let refused = bare
        .service
        .invoke_once("brand-assets", "Brand", &ask_of("coder", &[]));
    assert!(refused.is_err());
}

#[test]
fn an_items_picture_is_decoded_or_says_why_not() {
    let unit = brand_unit();
    let model = unit.service.model();
    let kind = Mutation::RegisterType {
        kind: "art".to_owned(),
        definition: json!({"name": "Art", "parts": [
            {"name": "content", "accepts": ["*/*"]}
        ]}),
    };
    model.apply(user(kind)).unwrap();
    let root = unit.rig.project.root.clone();
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/a.png"), png()).unwrap();
    std::fs::write(root.join("art/b.png"), b"not a picture").unwrap();
    std::fs::write(root.join("art/c.txt"), b"text").unwrap();
    for (id, path) in [
        ("a", "art/a.png"),
        ("b", "art/b.png"),
        ("c", "art/c.txt"),
        ("d", "art/d.png"),
    ] {
        let create = Mutation::CreateItem {
            kind: "art".to_owned(),
            id: Some(id.to_owned()),
            fields: Map::new(),
        };
        model.apply(user(create)).unwrap();
        if id != "d" {
            let set = Mutation::SetAsset {
                item: format!("art/{id}"),
                slot: "content".to_owned(),
                path: path.to_owned(),
            };
            model.apply(user(set)).unwrap();
        }
    }
    // d's part is set to a file that isn't there.
    let set = Mutation::SetAsset {
        item: "art/d".to_owned(),
        slot: "content".to_owned(),
        path: "art/d.png".to_owned(),
    };
    let _ = model.apply(user(set));
    let load = |id: &str| pictures::load(&root, model, &format!("art/{id}"), "content");
    let decoded = load("a").unwrap();
    assert_eq!((decoded.width, decoded.height), (1, 1));
    assert!(load("b").is_err());
    assert!(load("c").is_err());
    assert!(load("d").is_err());
    // A file of the slot by its place in it.
    let placed = |slot: &str| pictures::load(&root, model, "art/a", slot);
    assert!(placed("content#1").is_ok());
    assert!(placed("content#2").is_err());
    unit.rig.store.fail.set("load_item");
    assert!(load("a").is_err());
}

#[cfg(unix)]
#[test]
fn runs_stop_with_the_host_and_failures_to_remember_or_record_are_said() {
    let settings = polywright_core::settings::UserSettings {
        autonomy: polywright_core::decision::AutonomyLevel::GuideMe,
        ..polywright_core::settings::UserSettings::default()
    };
    let unit = Rig::new(Vec::new()).settings(settings).unit();
    let service = &unit.service;
    for (id, argv) in [("slow", json!(["sleep", "30"])), ("ok", json!(["true"]))] {
        let create = Mutation::CreateItem {
            kind: polywright_core::kind::COMMAND.to_owned(),
            id: Some(id.to_owned()),
            fields: fields(json!({"argv": argv})),
        };
        service.model().apply(user(create)).unwrap();
    }
    let ask = |command: &str| {
        service.panel(PanelCommand::Run {
            panel: "checks".to_owned(),
            command: command.to_owned(),
        });
        wait_for(&unit, "the approval", |event| match event {
            Event::Panel(PanelEvent::Approval { ask, .. }) => Some(ask.run),
            _ => None,
        })
    };
    // Remembering fails where the approvals file can't be written.
    let approvals = unit
        .rig
        .project
        .root
        .join(".polywright/local/approvals.json");
    std::fs::create_dir_all(&approvals).unwrap();
    // Each run's events are told apart by its number: the one allowed
    // always still runs once, and its news may come after the refusal.
    let running = |unit: &Unit, what: &str, run: u64, going: bool| {
        wait_for(unit, what, |event| match event {
            Event::Panel(PanelEvent::Running {
                run: at,
                going: now,
                ..
            }) if *at == run && *now == going => Some(()),
            _ => None,
        })
    };
    let ok = ask("command/ok");
    service.panel(PanelCommand::Approve {
        panel: "checks".to_owned(),
        run: ok,
        verdict: polywright_core::worker::RunVerdict::Always,
    });
    let mut why = None;
    let mut done = false;
    wait_until("the refusal and the run done", &mut || {
        for event in unit.link.drain() {
            match event {
                Event::Panel(PanelEvent::Refused { errors, .. }) => {
                    why = Some(errors[0].message.clone());
                }
                Event::Panel(PanelEvent::Running { run, going, .. }) => {
                    done |= run == ok && !going;
                }
                _ => {}
            }
        }
        why.is_some() && done
    });
    let why = why.unwrap_or_default();
    assert!(
        why.starts_with("PolyWright couldn't remember that"),
        "{why}"
    );
    // A run going stops with the host.
    let slow = ask("command/slow");
    service.panel(PanelCommand::Approve {
        panel: "checks".to_owned(),
        run: slow,
        verdict: polywright_core::worker::RunVerdict::Once,
    });
    running(&unit, "the run going", slow, true);
    service.stop_panels();
    running(&unit, "the run stopped", slow, false);
    // A command that can't be read, and a run that can't be recorded.
    service.panel(PanelCommand::Cancel {
        panel: "checks".to_owned(),
        run: 999,
    });
    let refused = |unit: &Unit| {
        wait_for(unit, "a refusal", |event| match event {
            Event::Panel(PanelEvent::Refused { .. }) => Some(()),
            _ => None,
        })
    };
    unit.rig.store.fail.set("load_item");
    service.run_command("checks", "command/ok");
    refused(&unit);
    unit.rig.store.fail.clear("load_item");
    let run = ask("command/ok");
    unit.rig.store.fail.set("save_item");
    service.approve_run("checks", run, polywright_core::worker::RunVerdict::Once);
    refused(&unit);
}

#[test]
fn a_binding_that_cant_resolve_shows_why_and_writes_that_only_cost_history_are_logged() {
    let unit = brand_unit();
    let named = std::collections::BTreeMap::new();
    let binding = Binding::new(Source::Named("nowhere".to_owned()));
    let slice = slices::resolve(
        (unit.service.model(), unit.service.transforms()),
        &binding,
        &ViewState::default(),
        &named,
    );
    assert!(matches!(slice, ModelSlice::Empty { hint } if !hint.is_empty()));
    assert_eq!(logged("testing", Err::<(), _>("no")), None);
    assert_eq!(logged("testing", Ok::<_, String>(3)), Some(3));
    with_service(&std::sync::Weak::new(), |_| panic!("no service"));
}

#[test]
fn a_panel_moves_between_the_project_and_this_machine() {
    let unit = brand_unit();
    let service = &unit.service;
    service.move_panel("brand-assets", PanelStorage::Local);
    let moved = unit.rig.store.inner.load_workspace().unwrap();
    assert_eq!(moved.views[0].storage, PanelStorage::Local);
    service.move_panel("brand-assets", PanelStorage::Committed);
    let back = unit.rig.store.inner.load_workspace().unwrap();
    assert_eq!(back.views[0].storage, PanelStorage::Committed);
    service.move_panel("nope", PanelStorage::Local);
    let mut broken = back.clone();
    broken.views[0].error = Some("bad".to_owned());
    unit.rig.store.inner.save_workspace(&broken).unwrap();
    service.move_panel("brand-assets", PanelStorage::Local);
    let mut said = Vec::new();
    wait_until("two refusals", &mut || {
        said.extend(
            unit.link
                .drain()
                .into_iter()
                .filter_map(|event| match event {
                    Event::Refused { message, .. } => Some(message),
                    _ => None,
                }),
        );
        said.len() >= 2
    });
    assert!(
        said.iter()
            .any(|said| said == crate::panel_moves::BROKEN_PANEL)
    );
}

#[test]
fn the_hub_hears_a_panel_file_and_a_sync_with_nothing_new_sends_nothing() {
    let unit = brand_unit();
    let service = &unit.service;
    *lock(&service.panels.poll) = Some(Duration::from_millis(20));
    service.start_panels();
    wait_for(&unit, "the panels", listed);
    service.sync_panels();
    let root = unit.rig.project.root.clone();
    let file = root.join(".polywright/panels/brand-assets.yaml");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, BRAND_ASSETS).unwrap();
    let record = root.join(".polywright/items/brand_asset/shore.yaml");
    std::fs::create_dir_all(record.parent().unwrap()).unwrap();
    std::fs::write(&record, "fields: {}\n").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    // Records alone, and a change read from disk, ask nothing of the
    // panels or History.
    service.panel_files_seen(Seen {
        records: vec![".polywright/items/brand_asset/shore.yaml".into()],
        ..Seen::default()
    });
    service.model_changed(&polywright_context::bus::Changed::default());
    // As shown already: nothing more is sent for the same workspace.
    service.panel_files_seen(Seen {
        workspace: true,
        ..Seen::default()
    });
    let sent = unit.link.drain();
    assert!(
        !sent
            .iter()
            .any(|event| matches!(event, Event::Panel(PanelEvent::Listed(_)))),
        "{sent:?}"
    );
    service.stop_panels();
}

/// The ids of the open model conflicts.
fn open_conflicts(unit: &Unit) -> Vec<String> {
    let pending = unit.service.pending_conflicts();
    pending.into_iter().map(|pending| pending.id).collect()
}

/// The last model snapshot sent.
fn last_model(unit: &Unit) -> Option<Arc<polywright_core::worker::ModelSnapshot>> {
    unit.link
        .drain()
        .into_iter()
        .rev()
        .find_map(|event| match event {
            Event::Panel(PanelEvent::Model(model)) => Some(model),
            _ => None,
        })
}

#[test]
fn files_changed_outside_are_checked_badged_and_settled_from_the_card() {
    use crate::resolve::model::tests::{disk_unit, png};
    let unit = disk_unit(Rig::new(Vec::new()));
    let service = &unit.service;
    *lock(&service.panels.poll) = Some(Duration::from_secs(3600));
    let file = unit.rig.project.root.join("art/hero.png");
    std::fs::write(&file, png([255; 4], Some([0, 0]))).unwrap();
    // The watcher saw the file: the copy over it is badged, not settled.
    service.panel_files_seen(Seen {
        files: vec!["art/hero.png".to_owned()],
        ..Seen::default()
    });
    let id = "stale:sprite/hero#picture".to_owned();
    assert_eq!(open_conflicts(&unit), std::slice::from_ref(&id));
    let model = last_model(&unit).expect("the badge is sent");
    assert_eq!(model.conflicts[0].id, id);
    assert!(unit.rig.backend.started().is_empty(), "nobody asked");
    // Settled from its card.
    service.panel(PanelCommand::Settle {
        conflict: id,
        choice: "discard".to_owned(),
    });
    wait_until("the card settled", &mut || open_conflicts(&unit).is_empty());
    // A poll and a panel coming into view look at the files too.
    std::fs::write(&file, png([0, 0, 0, 255], None)).unwrap();
    service.panel_files_seen(Seen {
        polled: true,
        ..Seen::default()
    });
    service.panel(PanelCommand::Resolve {
        panel: "brand-assets".to_owned(),
        requests: Vec::new(),
    });
    // A record edited by hand into something unreadable is badged.
    let record = ".polywright/items/sprite/hero.yaml";
    let good = std::fs::read_to_string(unit.rig.project.root.join(record)).unwrap();
    std::fs::write(unit.rig.project.root.join(record), "id: [broken").unwrap();
    service.panel_files_seen(Seen {
        records: vec![record.into()],
        ..Seen::default()
    });
    // The settle above may still send a snapshot made before the record
    // broke: the one waited for is the one with the badge.
    let model = wait_for(&unit, "the badge", |event| match event {
        Event::Panel(PanelEvent::Model(model)) if !model.problems.is_empty() => {
            Some(Arc::clone(model))
        }
        _ => None,
    });
    assert_eq!(model.problems[0].item.as_deref(), Some("sprite/hero"));
    std::fs::write(unit.rig.project.root.join(record), good).unwrap();
    service.panel_files_seen(Seen {
        records: vec![record.into()],
        ..Seen::default()
    });
    assert!(service.model().record_problems().is_empty());
    service.stop_panels();
}

#[test]
fn a_save_over_a_file_changed_outside_asks_the_resolver() {
    use crate::resolve::model::tests::{disk_unit, png};
    let unit = disk_unit(Rig::new(Vec::new()));
    let file = unit.rig.project.root.join("art/hero.png");
    std::fs::write(&file, png([255; 4], Some([0, 0]))).unwrap();
    unit.service.submit(
        "sprites",
        "canvas",
        "ctl.pixel_edit",
        vec![Mutation::CommitAsset {
            item: "sprite/hero".to_owned(),
            slot: "picture".to_owned(),
        }],
    );
    let refused = wait_for(&unit, "the refusal", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors.clone()),
        _ => None,
    });
    assert_eq!(refused[0].code, ErrorCode::StaleWorkingCopy);
    let request = unit.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.specialist, crate::resolve::CONFLICT_RESOLVER);
}

/// The generation the slices in `event` were read at.
fn generation(event: &Event) -> Option<u64> {
    match event {
        Event::Panel(PanelEvent::Slices { generation, .. }) => Some(*generation),
        _ => None,
    }
}

#[test]
fn slices_say_the_generation_they_were_read_at_and_a_read_overtaken_reads_again() {
    let unit = brand_unit();
    let service = &unit.service;
    service.start_panels();
    wait_for(&unit, "the panels", listed);
    let (table, _) = bindings();
    let asked = || vec![request(table.clone(), &ViewState::default())];
    let now = || service.panels.generation.load(Ordering::SeqCst);
    unit.link.drain();
    service.resolve_slices("brand-assets", asked());
    let first = wait_for(&unit, "the slices", generation);
    assert_eq!(first, now());
    // A change lands while every read goes on: read again, up to the
    // tries, and sent as old as it is.
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    {
        let reads = Arc::clone(&reads);
        let host = Arc::clone(service);
        *lock(&service.panels.resolving) = Some(Box::new(move || {
            reads.fetch_add(1, Ordering::SeqCst);
            host.panels.generation.fetch_add(1, Ordering::SeqCst);
        }));
    }
    service.resolve_slices("brand-assets", asked());
    assert_eq!(reads.load(Ordering::SeqCst), slices::RESOLVE_TRIES);
    let overtaken = wait_for(&unit, "the overtaken slices", generation);
    assert_eq!(overtaken, now() - 1, "the last read's");
    lock(&service.panels.resolving).take();
    // A change on the bus is a new generation, and its push says so.
    let before = now();
    service
        .model()
        .apply(user(Mutation::SetField {
            item: "brand_asset/logo".to_owned(),
            path: "/title".to_owned(),
            value: json!("Logo 2"),
        }))
        .unwrap();
    let pushed = wait_for(&unit, "the pushed slices", generation);
    assert!(pushed > before, "{pushed} > {before}");
    service.stop_panels();
}

#[test]
fn slices_no_longer_kept_live_are_told_to_the_ui() {
    let unit = brand_unit();
    let service = &unit.service;
    service.start_panels();
    wait_for(&unit, "the panels", listed);
    let (_, details) = bindings();
    let asked: Vec<SliceRequest> = (0..=slices::MAX_TRACKED)
        .map(|n| {
            let mut state = ViewState::default();
            state.select("asset", vec![format!("brand_asset/{n}")]);
            request(details.clone(), &state)
        })
        .collect();
    let oldest = asked[0].key.clone();
    let rest: Vec<String> = asked[1..]
        .iter()
        .map(|request| request.key.clone())
        .collect();
    service.resolve_slices("brand-assets", asked);
    let gone = wait_for(&unit, "the untracked slice", |event| match event {
        Event::Panel(PanelEvent::Untracked { keys, .. }) => Some(keys.clone()),
        _ => None,
    });
    assert_eq!(gone, [oldest]);
    // A panel gone from the workspace takes its slices with it.
    let workspace = WorkspaceManifest { views: Vec::new() };
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
    service.sync_panels();
    let (panel, gone) = wait_for(&unit, "the panel's slices", |event| match event {
        Event::Panel(PanelEvent::Untracked { panel, keys }) => Some((panel.clone(), keys.clone())),
        _ => None,
    });
    assert_eq!(panel, "brand-assets");
    assert_eq!(gone, rest);
    service.stop_panels();
}

#[test]
fn a_resolve_looks_at_the_files_at_most_every_so_often() {
    let unit = Rig::new(Vec::new()).unit();
    let host = &unit.service.panels;
    assert!(host.files_due(), "the first time");
    assert!(!host.files_due(), "a moment later");
    *lock(&host.files_looked) = Instant::now().checked_sub(CHECK_FILES_EVERY);
    assert!(host.files_due(), "once a while passed");
    // A Resolve a moment after the last look resolves without one.
    unit.service.panel(PanelCommand::Resolve {
        panel: "p".to_owned(),
        requests: Vec::new(),
    });
    wait_for(&unit, "the slices", slices);
    assert!(!host.files_due(), "not looked at again");
}

#[test]
fn a_panel_lists_tasks_as_items_and_hears_when_one_changes() {
    use polywright_core::TaskId;
    use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};

    let unit = brand_unit();
    let service = &unit.service;
    let task = TaskRecord {
        id: TaskId("task_1".to_owned()),
        conversation: None,
        specialist: "coder".to_owned(),
        title: "Wire the hop".to_owned(),
        instructions: "Make it hop".to_owned(),
        constraints: vec![],
        workdir: std::path::PathBuf::from("/work"),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Running { stage: None },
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
    };
    unit.rig.store.inner.save_task(&task).unwrap();
    let tasks = Binding::new(Source::Items {
        kind: "task".to_owned(),
        filter: Map::new(),
    });
    let state = ViewState::default();
    service.panel(PanelCommand::Resolve {
        panel: "brand-assets".to_owned(),
        requests: vec![request(tasks, &state)],
    });
    let got = wait_for(&unit, "the tasks", slices);
    let ModelSlice::Collection { items } = &got[0].1 else {
        panic!("{:?}", got[0].1)
    };
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].key, "task/task_1");
    assert_eq!(items[0].fields["title"], "Wire the hop");
    // A task's record changing on disk pushes the slice again.
    let renamed = TaskRecord {
        title: "Wire the stomp".to_owned(),
        ..task
    };
    unit.rig.store.inner.save_task(&renamed).unwrap();
    service.panel_files_seen(Seen {
        core: vec!["task/task_1".to_owned()],
        ..Seen::default()
    });
    let again = wait_for(&unit, "the tasks again", slices);
    let ModelSlice::Collection { items } = &again[0].1 else {
        panic!("{:?}", again[0].1)
    };
    assert_eq!(items[0].fields["title"], "Wire the stomp");
}

#[test]
fn an_agent_being_set_up_or_whose_setup_failed_stands_in_for_its_item() {
    let unit = brand_unit();
    let service = &unit.service;
    let agent: polywright_backend::tools::ProposedAgent = serde_json::from_value(json!({
        "id": "painter", "name": "Painter", "purpose": "p", "why": "w"
    }))
    .unwrap();
    service
        .state()
        .starting_agents
        .insert(agent.id.clone(), agent);
    service.state().failed_agents.insert(
        "sculptor".to_string(),
        ("Sculptor".to_string(), "no model".to_string()),
    );
    let missing = || ModelSlice::Empty {
        hint: "there is no item".to_owned(),
    };
    let of = |key: &str| Binding::new(Source::Item(ItemRef::parse(key)));
    let fields = |slice: ModelSlice| match slice {
        ModelSlice::Item { item } => (item.key, Value::Object(item.fields)),
        other => panic!("{other:?}"),
    };
    let (key, said) = fields(service.agent_stand_in(&of("agent/painter"), missing()));
    assert_eq!(key, "agent/painter");
    assert_eq!(
        said,
        json!({"name": "Painter", "status": slices::SETTING_UP})
    );
    let (_, said) = fields(service.agent_stand_in(&of("agent/sculptor"), missing()));
    assert_eq!(
        said,
        json!({"name": "Sculptor", "status": "failed", "now": "no model"})
    );
    // Anything else is as it resolved.
    for key in ["agent/nobody", "brand_asset/logo", "$asset"] {
        let slice = service.agent_stand_in(&of(key), missing());
        assert_eq!(slice, missing(), "{key}");
    }
    let found = ModelSlice::Pending;
    assert_eq!(
        service.agent_stand_in(&of("agent/painter"), found.clone()),
        found
    );
}

#[test]
fn a_create_button_s_item_is_made_under_its_id_and_linked_from_the_picked_one() {
    let unit = brand_unit();
    let service = &unit.service;
    let model = service.model();
    // An album links to its cover, a brand asset; one album has none.
    let kind = Mutation::RegisterType {
        kind: "album".to_owned(),
        definition: json!({
            "name": "Album",
            "fields": {"type": "object", "properties": {"title": {"type": "string"}}},
            "refs": [{"name": "cover", "kind": "brand_asset"}],
        }),
    };
    model.apply(user(kind)).unwrap();
    let album = Mutation::CreateItem {
        kind: "album".to_owned(),
        id: Some("first".to_owned()),
        fields: fields(json!({"title": "First"})),
    };
    model.apply(user(album)).unwrap();
    // What the button sends when "Add cover" is pressed on it.
    service.panel(PanelCommand::Submit {
        panel: "brand-assets".to_owned(),
        component: "cover".to_owned(),
        pack: "ctl.create".to_owned(),
        mutations: vec![
            Mutation::CreateItem {
                kind: "brand_asset".to_owned(),
                id: Some("first-cover".to_owned()),
                fields: fields(json!({"title": "Brand asset 3"})),
            },
            Mutation::AddLink {
                from: "album/first".to_owned(),
                link: "cover".to_owned(),
                to: "brand_asset/first-cover".to_owned(),
            },
        ],
    });
    let made = wait_for(&unit, "what was made", |event| match event {
        Event::Panel(PanelEvent::Created { key, .. }) => Some(key.clone()),
        _ => None,
    });
    assert_eq!(made, "brand_asset/first-cover");
    // Made under the id it was sent with, and linked.
    wait_until("the link", &mut || {
        let key = polywright_core::item::ItemKey::parse("album/first").unwrap();
        let album = service.model().backend().load_item(&key).unwrap().unwrap();
        album.refs.iter().any(|to| {
            to.name == "cover" && to.kind.as_str() == "brand_asset" && to.id.0 == "first-cover"
        })
    });
}
