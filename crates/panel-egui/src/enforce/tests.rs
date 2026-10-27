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
    enforce("panel", "inst", attached, &spec(pack), &decls(), output)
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
    assert_eq!(errors[0].expected.as_deref(), Some("SetField"));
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
fn applying_a_write_reports_whether_it_changed_anything() {
    let mut state = ViewState::default();
    assert!(apply_write(&mut state, write("asset", items(&["k/a"]))));
    assert!(!apply_write(&mut state, write("asset", items(&["k/a"]))));
    assert!(apply_write(&mut state, write("asset", items(&["k/b"]))));
    assert!(apply_write(&mut state, write("asset", items(&[]))));
    assert!(state.selections.is_empty());
    assert!(!apply_write(&mut state, write("asset", items(&[]))));
    assert!(apply_write(&mut state, write("region", region())));
    assert_eq!(MutationKind::ALL.len(), 16);
}
