//! Where a panel's header entries sit.

use super::*;
use crate::yaml::parse_panel;

/// A panel with `layout`, the selection `track` filled by the table in
/// slot `list`, shown too by the card in slot `card`, and `header`.
fn scopes(layout: &str, header: &str) -> Vec<HeaderScope> {
    let yaml = format!(
        "panel_id: p\ntitle: P\nlayout: {layout}\nselections:\n  track: {{kind: brand_asset}}\n\
         header:\n{header}\ncomponents:\n  - slot: list\n    component: view.table\n    bind: \
         {{items: [brand_asset]}}\n    controllers: [{{pack: ctl.select, into: track}}]\n  - slot: \
         card\n    component: view.item_card\n    bind: {{item: $track}}\n  - slot: other\n    \
         component: view.item_card\n    bind: {{item: brand_asset/logo}}\n"
    );
    let spec = parse_panel(&yaml).unwrap();
    header_scopes(&spec, Some(&spec.layout))
}

const COMPOSE: &str = "  - controllers: [{pack: ctl.invoke, agent: composer, item: $track, \
                       label: Compose, prompt: Go}]";
const STATUS_OF_COMPOSER: &str =
    "  - component: view.agent_status\n    bind: {item: agent/composer}";

fn home(path: &str, tabs: &[usize]) -> TabHome {
    TabHome {
        path: path.to_owned(),
        tabs: tabs.to_vec(),
    }
}

#[test]
fn an_entry_whose_selection_only_a_tab_shows_sits_under_that_tab() {
    let layout = "{tabs: [{title: A, content: {split: {direction: vertical, a: list, b: card}}}, \
                  {title: B, content: other}]}";
    assert_eq!(
        scopes(layout, COMPOSE),
        [HeaderScope::Tabs(vec![home("root", &[0])])]
    );
}

#[test]
fn an_entry_a_view_outside_the_tabs_shows_or_that_works_on_no_selection_is_panel_wide() {
    let outside = "{split: {direction: vertical, a: list, b: {tabs: [{title: A, content: card}]}}}";
    assert_eq!(scopes(outside, COMPOSE), [HeaderScope::Wide]);
    let none = "  - controllers: [{pack: ctl.create, kind: brand_asset, label: New}]";
    let tabs = "{tabs: [{title: A, content: list}]}";
    assert_eq!(scopes(tabs, none), [HeaderScope::Wide]);
}

#[test]
fn inner_tabs_that_all_show_the_selection_leave_the_entry_under_the_outer_strip() {
    let layout = "{tabs: [{title: Sprites, content: {tabs: [{title: List, content: list}, \
                  {title: Card, content: card}]}}, {title: Notes, content: other}]}";
    assert_eq!(
        scopes(layout, COMPOSE),
        [HeaderScope::Tabs(vec![home("root", &[0])])]
    );
}

#[test]
fn inner_tabs_that_tell_the_views_apart_take_the_entry_under_their_strip() {
    let layout = "{tabs: [{title: Music, content: {tabs: [{title: Tracks, content: {split: \
                  {direction: vertical, a: list, b: card}}}, {title: Notes, content: other}]}}, \
                  {title: Effects, content: other}]}";
    assert_eq!(
        scopes(layout, COMPOSE),
        [HeaderScope::Tabs(vec![home("root/tab0", &[0])])]
    );
}

#[test]
fn the_step_down_repeats_for_tabs_three_deep() {
    let layout = "{tabs: [{title: A, content: {tabs: [{title: B, content: {tabs: [{title: C, \
                  content: {split: {direction: vertical, a: list, b: card}}}, {title: D, \
                  content: other}]}}, {title: E, content: other}]}}, {title: F, content: other}]}";
    assert_eq!(
        scopes(layout, COMPOSE),
        [HeaderScope::Tabs(vec![home("root/tab0/tab0", &[0])])]
    );
}

#[test]
fn a_view_beside_the_inner_tabs_keeps_the_entry_under_the_outer_strip() {
    let layout = "{tabs: [{title: Music, content: {split: {direction: vertical, a: card, b: \
                  {tabs: [{title: Tracks, content: list}, {title: Notes, content: other}]}}}}, \
                  {title: Effects, content: other}]}";
    assert_eq!(
        scopes(layout, COMPOSE),
        [HeaderScope::Tabs(vec![home("root", &[0])])]
    );
}

#[test]
fn a_view_with_no_slot_shows_the_selection_on_every_tab_so_the_entry_is_panel_wide() {
    let yaml = format!(
        "panel_id: p\ntitle: P\nlayout: {{tabs: [{{title: A, content: list}}]}}\nselections:\n  \
         track: {{kind: brand_asset}}\nheader:\n{COMPOSE}\ncomponents:\n  - slot: list\n    \
         component: view.table\n    bind: {{items: [brand_asset]}}\n    controllers: \
         [{{pack: ctl.select, into: track}}]\n  - component: view.item_card\n    bind: \
         {{item: $track}}\n"
    );
    let spec = parse_panel(&yaml).unwrap();
    assert_eq!(
        header_scopes(&spec, Some(&spec.layout)),
        [HeaderScope::Wide]
    );
    // A layout that did not expand leaves every entry panel-wide.
    assert_eq!(header_scopes(&spec, None), [HeaderScope::Wide]);
}

#[test]
fn two_tab_rows_that_both_hold_the_selection_each_get_the_entry() {
    let layout = "{split: {direction: horizontal, a: {tabs: [{title: A, content: other}, \
                  {title: B, content: list}]}, b: {grid: {rows: 1, cols: 1, cells: [{tabs: \
                  [{title: C, content: card}]}]}}}}";
    assert_eq!(
        scopes(layout, COMPOSE),
        [HeaderScope::Tabs(vec![
            home("root/a", &[1]),
            home("root/b/0", &[0])
        ])]
    );
}

#[test]
fn an_agent_s_status_goes_with_its_buttons_and_only_when_all_are_under_tabs() {
    let tabs = "{tabs: [{title: A, content: list}, {title: B, content: card}]}";
    let both = format!("{STATUS_OF_COMPOSER}\n{COMPOSE}");
    let found = scopes(tabs, &both);
    assert_eq!(found[0], found[1]);
    assert_ne!(found[0], HeaderScope::Wide);
    // Another button of the agent that is panel-wide keeps the status so.
    let plain = "  - controllers: [{pack: ctl.invoke, agent: composer, label: Go, prompt: Go}]";
    let mixed = format!("{STATUS_OF_COMPOSER}\n{COMPOSE}\n{plain}");
    assert_eq!(scopes(tabs, &mixed)[0], HeaderScope::Wide);
    // A status with no buttons, and one that is not of an agent.
    assert_eq!(scopes(tabs, STATUS_OF_COMPOSER), [HeaderScope::Wide]);
    let loose = "  - component: view.agent_status\n    bind: {item: $track}";
    assert_eq!(scopes(tabs, loose), [HeaderScope::Wide]);
    let named = "  - component: view.agent_status\n    bind: {item: brand_asset/logo}";
    assert_eq!(scopes(tabs, named), [HeaderScope::Wide]);
    let plain_component = "  - component: view.item_card\n    bind: {item: brand_asset/logo}";
    assert_eq!(scopes(tabs, plain_component), [HeaderScope::Wide]);
}

#[test]
fn a_status_merges_the_tabs_of_all_its_buttons() {
    let layout = "{tabs: [{title: A, content: list}, {title: B, content: card}, \
                  {title: C, content: other}]}";
    let two = format!("{STATUS_OF_COMPOSER}\n{COMPOSE}\n{COMPOSE}");
    assert_eq!(
        scopes(layout, &two)[0],
        HeaderScope::Tabs(vec![home("root", &[0, 1])])
    );
    let split = "{split: {direction: horizontal, a: {tabs: [{title: A, content: list}]}, b: \
                 {tabs: [{title: B, content: card}]}}}";
    assert_eq!(
        scopes(split, &two)[0],
        HeaderScope::Tabs(vec![home("root/a", &[0]), home("root/b", &[0])])
    );
}

#[test]
fn entries_show_together_unless_they_share_a_tab_row_and_no_tab() {
    let tabs = |path: &str, at: &[usize]| HeaderScope::Tabs(vec![home(path, at)]);
    assert!(HeaderScope::Wide.shows_with(&tabs("root", &[0])));
    assert!(tabs("root", &[0]).shows_with(&HeaderScope::Wide));
    assert!(tabs("root", &[0, 1]).shows_with(&tabs("root", &[1])));
    assert!(!tabs("root", &[0]).shows_with(&tabs("root", &[1])));
    // Different tab rows are both on screen.
    assert!(tabs("root/a", &[0]).shows_with(&tabs("root/b", &[1])));
}
