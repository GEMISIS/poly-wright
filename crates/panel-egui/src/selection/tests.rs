use panel_spec::slice::SelectionValue;
use panel_spec::spec::{Cardinality, SelectionDecl, SelectionDefault};

use super::*;

fn decl(default: SelectionDefault, cardinality: Cardinality) -> SelectionDecl {
    SelectionDecl {
        kind: Some("k".into()),
        cardinality,
        default,
        ..SelectionDecl::default()
    }
}

fn pool(keys: &[&str]) -> Pools {
    let mut pools = Pools::new();
    pools.insert(
        "s".into(),
        Some(keys.iter().map(|key| (*key).to_owned()).collect()),
    );
    pools
}

fn decls(default: SelectionDefault, cardinality: Cardinality) -> BTreeMap<String, SelectionDecl> {
    let mut decls = BTreeMap::new();
    decls.insert("s".to_owned(), decl(default, cardinality));
    decls
}

fn gone(_: &str) -> Option<String> {
    None
}

fn run(
    decls: &BTreeMap<String, SelectionDecl>,
    state: &mut ViewState,
    pools: &Pools,
) -> Vec<String> {
    reconcile(decls, state, pools, &gone)
}

#[test]
fn the_first_item_is_picked_when_the_default_says_so() {
    let mut state = ViewState::default();
    let decls = decls(SelectionDefault::First, Cardinality::One);
    assert_eq!(run(&decls, &mut state, &pool(&["a", "b"])), ["s"]);
    assert_eq!(state.selected("s"), ["a"]);
    // Settled: nothing changes the next time.
    assert!(run(&decls, &mut state, &pool(&["a", "b"])).is_empty());
    // Nothing to pick from: nothing picked.
    let mut state = ViewState::default();
    assert!(run(&decls, &mut state, &pool(&[])).is_empty());
}

#[test]
fn none_and_last_used_stay_empty() {
    for default in [SelectionDefault::None, SelectionDefault::LastUsed] {
        let mut state = ViewState::default();
        assert!(run(&decls(default, Cardinality::One), &mut state, &pool(&["a"])).is_empty());
        assert!(state.selected("s").is_empty());
    }
}

#[test]
fn a_selected_item_stays_selected_wherever_it_moves() {
    let mut state = ViewState::default();
    state.select("s", vec!["b".into()]);
    let decls = decls(SelectionDefault::First, Cardinality::One);
    assert!(run(&decls, &mut state, &pool(&["c", "b", "a"])).is_empty());
    assert_eq!(state.selected("s"), ["b"]);
}

#[test]
fn a_gone_item_clears_the_selection_or_follows_its_tombstone() {
    let decls_none = decls(SelectionDefault::None, Cardinality::One);
    let mut state = ViewState::default();
    state.select("s", vec!["x".into()]);
    assert_eq!(run(&decls_none, &mut state, &pool(&["a"])), ["s"]);
    assert!(state.selections.is_empty());
    // Follows a tombstone to a survivor that is there...
    let mut state = ViewState::default();
    state.select("s", vec!["x".into()]);
    let changed = reconcile(&decls_none, &mut state, &pool(&["a"]), &|key| {
        (key == "x").then(|| "a".to_owned())
    });
    assert_eq!(changed, ["s"]);
    assert_eq!(state.selected("s"), ["a"]);
    // ...but not to one that is not (or one already selected).
    let mut state = ViewState::default();
    state.select("s", vec!["x".into()]);
    reconcile(&decls_none, &mut state, &pool(&["a"]), &|_| {
        Some("zzz".into())
    });
    assert!(state.selected("s").is_empty());
    let decls_many = decls(SelectionDefault::None, Cardinality::Many);
    let mut state = ViewState::default();
    state.select("s", vec!["a".into(), "x".into()]);
    reconcile(&decls_many, &mut state, &pool(&["a"]), &|_| {
        Some("a".into())
    });
    assert_eq!(state.selected("s"), ["a"]);
}

#[test]
fn a_one_selection_holds_one_and_a_many_selection_keeps_its_items() {
    let mut state = ViewState::default();
    state.select("s", vec!["a".into(), "b".into()]);
    run(
        &decls(SelectionDefault::None, Cardinality::One),
        &mut state,
        &pool(&["a", "b"]),
    );
    assert_eq!(state.selected("s"), ["a"]);
    let mut state = ViewState::default();
    state.select("s", vec!["a".into(), "b".into(), "gone".into()]);
    run(
        &decls(SelectionDefault::None, Cardinality::Many),
        &mut state,
        &pool(&["a", "b"]),
    );
    assert_eq!(state.selected("s"), ["a", "b"]);
}

#[test]
fn a_selection_with_no_known_feed_and_region_selections_are_left_alone() {
    let mut state = ViewState::default();
    state.select("s", vec!["x".into()]);
    let decls = decls(SelectionDefault::First, Cardinality::One);
    // Not fed at all, or fed by something still pending.
    assert!(run(&decls, &mut state, &Pools::new()).is_empty());
    let mut unknown = Pools::new();
    unknown.insert("s".into(), None);
    assert!(run(&decls, &mut state, &unknown).is_empty());
    assert_eq!(state.selected("s"), ["x"]);
    // A region selection is not an item selection.
    let mut region_decls = BTreeMap::new();
    region_decls.insert(
        "r".to_owned(),
        SelectionDecl {
            of: Some("preview".into()),
            ..SelectionDecl::default()
        },
    );
    let mut state = ViewState::default();
    state.selections.insert(
        "r".into(),
        SelectionValue::Items {
            items: vec!["x".into()],
        },
    );
    let mut pools = Pools::new();
    pools.insert("r".into(), Some(Vec::new()));
    assert!(run(&region_decls, &mut state, &pools).is_empty());
}
