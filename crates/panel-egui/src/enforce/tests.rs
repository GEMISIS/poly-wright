use panel_spec::slice::{Mutation, MutationKind, Region};
use panel_spec::{Catalog, ErrorCode};
use serde_json::{Map, json};

use super::*;
use crate::pack::PendingCreate;

fn decls() -> BTreeMap<String, SelectionDecl> {
    let mut decls = BTreeMap::new();
    decls.insert(
        "asset".to_owned(),
        SelectionDecl {
            kind: Some("brand_asset".into()),
            ..SelectionDecl::default()
        },
    );
    decls.insert(
        "region".to_owned(),
        SelectionDecl {
            of: Some("preview".into()),
            ..SelectionDecl::default()
        },
    );
    decls
}

fn spec(id: &str) -> PackSpec {
    Catalog::builtin().pack(id).unwrap().clone()
}

fn set_field() -> Mutation {
    Mutation::SetField {
        item: "k/a".into(),
        path: "/t".into(),
        value: json!(1),
    }
}

fn delete() -> Mutation {
    Mutation::DeleteItem { item: "k/a".into() }
}

fn write(name: &str, value: SelectionValue) -> SelectionWrite {
    SelectionWrite {
        name: name.into(),
        value,
    }
}

fn items(keys: &[&str]) -> SelectionValue {
    SelectionValue::Items {
        items: keys.iter().map(|key| (*key).to_owned()).collect(),
    }
}

fn region() -> SelectionValue {
    SelectionValue::Region(Region::Rect {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    })
}

fn enforced(
    pack: &str,
    attached: &PackRef,
    output: PackOutput,
) -> (PackOutput, Vec<panel_spec::PanelError>) {
    let slice = shown();
    let bound = Bound {
        slice: &slice,
        binding: None,
    };
    enforce(
        "panel",
        "inst",
        attached,
        &spec(pack),
        &decls(),
        bound,
        output,
    )
}

/// What the component shows in these tests: the item `k/a`.
fn shown() -> ModelSlice {
    ModelSlice::Collection {
        items: vec![panel_spec::slice::SliceItem::new("k", "a")],
    }
}

#[test]
fn mutations_outside_the_emits_list_are_dropped_and_reported() {
    let output = PackOutput {
        mutations: vec![set_field(), delete()],
        ..PackOutput::default()
    };
    let (kept, errors) = enforced("ctl.field_edit", &PackRef::new("ctl.field_edit"), output);
    assert_eq!(kept.mutations, [set_field()]);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, ErrorCode::MutationNotPermitted);
    assert_eq!(
        errors[0].expected.as_deref(),
        Some("SetField, AddLink, RemoveLink")
    );
    assert_eq!(errors[0].actual.as_deref(), Some("DeleteItem"));
    assert_eq!(errors[0].at.pack.as_deref(), Some("ctl.field_edit"));
    // A pack that emits nothing may emit nothing.
    let output = PackOutput {
        mutations: vec![set_field()],
        ..PackOutput::default()
    };
    let (kept, errors) = enforced("ctl.select", &PackRef::new("ctl.select"), output);
    assert!(kept.mutations.is_empty());
    assert_eq!(errors[0].expected.as_deref(), Some("no mutations"));
}

#[test]
fn a_bridge_may_emit_only_what_the_spec_lists() {
    let mut attached = PackRef::new("ctl.web_bridge");
    attached
        .params
        .insert("emits".into(), json!(["SetField", "Nonsense"]));
    let output = PackOutput {
        mutations: vec![set_field(), delete()],
        ..PackOutput::default()
    };
    let (kept, errors) = enforced("ctl.web_bridge", &attached, output);
    assert_eq!(kept.mutations, [set_field()]);
    assert_eq!(errors.len(), 1);
}

#[test]
fn selection_writes_need_a_pack_that_writes_a_declared_selection_of_the_right_shape() {
    let select = PackRef::new("ctl.select");
    // Fine: a declared item selection; a `one` takes its first.
    let (kept, errors) = enforced(
        "ctl.select",
        &select,
        PackOutput {
            selection_writes: vec![write("asset", items(&["k/a", "k/b"]))],
            ..PackOutput::default()
        },
    );
    assert!(errors.is_empty());
    assert_eq!(kept.selection_writes[0].value, items(&["k/a"]));
    // Many keeps them all.
    let mut many = decls();
    many.get_mut("asset").unwrap().cardinality = panel_spec::spec::Cardinality::Many;
    let (kept, _) = enforce(
        "p",
        "i",
        &select,
        &spec("ctl.select"),
        &many,
        Bound {
            slice: &shown(),
            binding: None,
        },
        PackOutput {
            selection_writes: vec![write("asset", items(&["k/a", "k/b"]))],
            ..PackOutput::default()
        },
    );
    assert_eq!(kept.selection_writes[0].value, items(&["k/a", "k/b"]));
    // Undeclared, with a suggestion.
    let (kept, errors) = enforced(
        "ctl.select",
        &select,
        PackOutput {
            selection_writes: vec![write("assset", items(&["k/a"]))],
            ..PackOutput::default()
        },
    );
    assert!(kept.selection_writes.is_empty());
    assert_eq!(errors[0].code, ErrorCode::UnknownSelection);
    assert_eq!(errors[0].suggestions, ["asset"]);
    // A pack that does not write selections.
    let (_, errors) = enforced(
        "ctl.field_edit",
        &PackRef::new("ctl.field_edit"),
        PackOutput {
            selection_writes: vec![write("asset", items(&["k/a"]))],
            ..PackOutput::default()
        },
    );
    assert!(errors[0].message.contains("does not write selections"));
    // A region for an item selection, and items for a region selection.
    let (_, errors) = enforced(
        "ctl.select_region",
        &PackRef::new("ctl.select_region"),
        PackOutput {
            selection_writes: vec![write("asset", region()), write("region", items(&["k/a"]))],
            ..PackOutput::default()
        },
    );
    assert_eq!(errors.len(), 2);
    assert!(errors.iter().all(|e| e.code == ErrorCode::ShapeMismatch));
    // A region needs a pack that selects regions.
    let (kept, errors) = enforced(
        "ctl.select",
        &select,
        PackOutput {
            selection_writes: vec![write("region", region())],
            ..PackOutput::default()
        },
    );
    assert!(kept.selection_writes.is_empty());
    assert!(errors[0].message.contains("may not select regions"));
    let (kept, errors) = enforced(
        "ctl.select_region",
        &PackRef::new("ctl.select_region"),
        PackOutput {
            selection_writes: vec![write("region", region())],
            ..PackOutput::default()
        },
    );
    assert!(errors.is_empty());
    assert_eq!(kept.selection_writes.len(), 1);
}

#[test]
fn a_pending_create_is_kept_only_with_its_create_item() {
    let create = Mutation::CreateItem {
        kind: "k".into(),
        id: None,
        fields: Map::new(),
    };
    let pending = PendingCreate {
        kind: "k".into(),
        select: None,
    };
    let attached = PackRef::new("ctl.create");
    let (kept, _) = enforced(
        "ctl.create",
        &attached,
        PackOutput {
            mutations: vec![create],
            pending_create: Some(pending.clone()),
            ..PackOutput::default()
        },
    );
    assert_eq!(kept.pending_create, Some(pending.clone()));
    let (kept, _) = enforced(
        "ctl.create",
        &attached,
        PackOutput {
            mutations: vec![delete()],
            pending_create: Some(pending),
            ..PackOutput::default()
        },
    );
    assert!(kept.pending_create.is_none());
}

#[test]
fn a_pending_create_is_kept_with_a_copy_into_a_new_item_only() {
    let copy = |onto: Option<&str>| Mutation::CopyItem {
        from: "k/a".into(),
        onto: onto.map(str::to_owned),
        kind: None,
        id: None,
        fields: None,
        parts: None,
        links: None,
        map: Default::default(),
        set: Map::new(),
    };
    let pending = PendingCreate {
        kind: "k".into(),
        select: None,
    };
    let attached = PackRef::new("ctl.copy");
    for (onto, kept) in [(None, Some(pending.clone())), (Some("k/b"), None)] {
        let (out, errors) = enforced(
            "ctl.copy",
            &attached,
            PackOutput {
                mutations: vec![copy(onto)],
                pending_create: Some(pending.clone()),
                ..PackOutput::default()
            },
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(out.mutations.len(), 1);
        assert_eq!(out.pending_create, kept);
    }
}

#[test]
fn applying_a_write_reports_whether_it_changed_anything() {
    let mut state = ViewState::default();
    assert!(apply_write(&mut state, write("asset", items(&["k/a"]))));
    assert!(!apply_write(&mut state, write("asset", items(&["k/a"]))));
    assert!(apply_write(&mut state, write("asset", items(&["k/b"]))));
    assert!(apply_write(&mut state, write("asset", items(&[]))));
    assert!(state.selections.is_empty());
    assert!(!apply_write(&mut state, write("asset", items(&[]))));
    assert!(apply_write(&mut state, write("region", region())));
    assert_eq!(MutationKind::ALL.len(), 24);
}

#[test]
fn a_bridge_may_change_only_what_its_component_is_bound_to() {
    let mut attached = PackRef::new("ctl.web_bridge");
    attached.params.insert(
        "emits".into(),
        json!([
            "SetField",
            "DeleteItem",
            "CreateItem",
            "MergeItems",
            "RegisterType",
            "AddLink"
        ]),
    );
    let elsewhere = Mutation::DeleteItem {
        item: "project/important".into(),
    };
    let create = |kind: &str| Mutation::CreateItem {
        kind: kind.into(),
        id: None,
        fields: Map::new(),
    };
    let merge = |duplicate: &str| Mutation::MergeItems {
        survivor: "k/a".into(),
        duplicate: duplicate.into(),
    };
    let link = |from: &str| Mutation::AddLink {
        from: from.into(),
        link: "l".into(),
        to: "project/important".into(),
    };
    let register = Mutation::RegisterType {
        kind: "k".into(),
        definition: json!({}),
    };
    let output = PackOutput {
        mutations: vec![
            set_field(),
            elsewhere,
            create("k"),
            create("project"),
            merge("k/a"),
            merge("k/zz"),
            register,
            link("k/a"),
            link("project/x"),
        ],
        ..PackOutput::default()
    };
    let (kept, errors) = enforced("ctl.web_bridge", &attached, output);
    assert_eq!(
        kept.mutations,
        [set_field(), create("k"), merge("k/a"), link("k/a")]
    );
    assert_eq!(errors.len(), 5, "{errors:?}");
    assert!(
        errors
            .iter()
            .all(|e| e.code == ErrorCode::MutationNotPermitted)
    );
    assert!(
        errors[0]
            .message
            .contains("only change what it is bound to")
    );
    assert_eq!(errors[0].actual.as_deref(), Some("project/important"));
    // A collection with nothing in it yet still takes creations of the
    // kind its binding names.
    let empty = ModelSlice::Collection { items: Vec::new() };
    let binding = Binding::new(Source::Items {
        kind: "note".into(),
        filter: Map::new(),
    });
    let bound = Bound {
        slice: &empty,
        binding: Some(&binding),
    };
    assert!(bound.covers(&create("note")));
    assert!(!bound.covers(&create("k")));
    let one = ModelSlice::Asset {
        item: panel_spec::slice::SliceItem::new("pic", "a"),
        slot: "content".into(),
    };
    let bound = Bound {
        slice: &one,
        binding: None,
    };
    assert!(bound.covers(&create("pic")));
    assert!(!bound.covers(&Mutation::DeleteItem {
        item: "pic/b".into()
    }));
    let item = ModelSlice::Item {
        item: panel_spec::slice::SliceItem::new("doc", "a"),
    };
    let bound = Bound {
        slice: &item,
        binding: None,
    };
    assert!(bound.covers(&create("doc")));
    // A copy into a new item is a creation, of the kind it names or the
    // copied item's; a copy onto an item changes that item.
    let copy = |from: &str, onto: Option<&str>, kind: Option<&str>| Mutation::CopyItem {
        from: from.into(),
        onto: onto.map(str::to_owned),
        kind: kind.map(str::to_owned),
        id: None,
        fields: None,
        parts: None,
        links: None,
        map: Default::default(),
        set: Map::new(),
    };
    assert!(bound.covers(&copy("doc/a", None, None)));
    assert!(bound.covers(&copy("note/n", None, Some("doc"))));
    assert!(!bound.covers(&copy("doc/a", None, Some("note"))));
    assert!(!bound.covers(&copy("note/n", None, None)));
    assert!(bound.covers(&copy("note/n", Some("doc/a"), None)));
    assert!(!bound.covers(&copy("doc/a", Some("note/n"), None)));
    // Nothing shown yet: nothing to change.
    let bound = Bound {
        slice: &ModelSlice::Pending,
        binding: None,
    };
    assert!(!bound.covers(&create("doc")));
    // A built-in pack keeps its own reach.
    let (kept, errors) = enforced(
        "ctl.field_edit",
        &PackRef::new("ctl.field_edit"),
        PackOutput {
            mutations: vec![Mutation::SetField {
                item: "x/y".into(),
                path: "/t".into(),
                value: json!(1),
            }],
            ..PackOutput::default()
        },
    );
    assert_eq!((kept.mutations.len(), errors.len()), (1, 0));
}

#[test]
fn a_stop_needs_a_pack_that_runs_or_asks() {
    let stopping = || PackOutput {
        stop: Some(panel_spec::ActionKey::command("command/test")),
        ..PackOutput::default()
    };
    let (kept, errors) = enforced("ctl.select", &PackRef::new("ctl.select"), stopping());
    assert_eq!(kept.stop, None);
    assert!(errors[0].message.contains("may not stop"), "{errors:?}");
    for pack in ["ctl.run", "ctl.invoke"] {
        let (kept, errors) = enforced(pack, &PackRef::new(pack), stopping());
        assert!(kept.stop.is_some() && errors.is_empty(), "{pack}");
    }
}

#[test]
fn agent_and_run_requests_need_a_pack_that_may_make_them() {
    let invoke = || crate::pack::InvokeRequest {
        agent: "a".into(),
        prompt: String::new(),
        items: Vec::new(),
        region: None,
        halo: None,
        ..Default::default()
    };
    let run = |command: &str| crate::pack::RunRequest {
        command: command.into(),
        component: String::new(),
    };
    let asking = |command: &str| PackOutput {
        invoke: Some(invoke()),
        run: Some(run(command)),
        ..PackOutput::default()
    };
    // A pack that may do neither.
    let (kept, errors) = enforced(
        "ctl.select",
        &PackRef::new("ctl.select"),
        asking("command/test"),
    );
    assert_eq!((kept.invoke, kept.run), (None, None));
    assert_eq!(errors.len(), 2);
    assert!(errors[0].message.contains("may not ask an agent"));
    // The agent button may ask an agent but not run.
    let (kept, _) = enforced(
        "ctl.invoke",
        &PackRef::new("ctl.invoke"),
        asking("command/test"),
    );
    assert!(kept.invoke.is_some() && kept.run.is_none());
    // The run button may run a command item, and nothing else.
    let (kept, errors) = enforced("ctl.run", &PackRef::new("ctl.run"), asking("command/test"));
    assert_eq!(kept.run, Some(run("command/test")));
    assert_eq!(errors.len(), 1, "no agent");
    for not_a_command in ["note/a", "command/", "rm -rf"] {
        let (kept, errors) = enforced(
            "ctl.run",
            &PackRef::new("ctl.run"),
            PackOutput {
                run: Some(run(not_a_command)),
                ..PackOutput::default()
            },
        );
        assert_eq!(kept.run, None, "{not_a_command}");
        assert!(errors[0].message.contains("only a command item"));
    }
}
