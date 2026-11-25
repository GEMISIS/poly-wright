//! The agent and run buttons: fixed contexts, prompts rendered from their
//! templates at the press, and their live states.

use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::action::{Action, ActionKey, ActionState};
use panel_spec::slice::ViewState;
use serde_json::json;

use super::*;
use crate::tests::{Bench, FakeHost, item, panel_harness, view_of};

const LOGO: &str = "brand_asset/logo";
const ICON: &str = "brand_asset/icon";

fn harness(
    yaml: &str,
    host: FakeHost,
    saved: Option<ViewState>,
) -> egui_kittest::Harness<'static, Bench> {
    panel_harness(view_of(yaml, saved), host, egui::vec2(900.0, 600.0))
}

/// Two Regenerate buttons, one per asset, each with a fixed item and slot.
const REGENERATE: &str = r#"
panel_id: sheets
title: Sheets
layout: { split: { direction: horizontal, a: logo, b: icon } }
components:
  - slot: logo
    component: view.item_card
    bind: { item: "brand_asset/logo" }
    controllers: [{ pack: ctl.invoke, agent: maker, item: "brand_asset/logo", slot: content, prompt: "Draw it again", label: "Regenerate logo" }]
  - slot: icon
    component: view.item_card
    bind: { item: "brand_asset/icon" }
    controllers: [{ pack: ctl.invoke, agent: maker, item: "brand_asset/icon", slot: content, prompt: "Draw it again", label: "Regenerate icon" }]
"#;

fn key(item: &str) -> ActionKey {
    ActionKey::agent("maker", vec![item.to_owned()], Some("content".to_owned()))
}

fn action(key: ActionKey, state: ActionState) -> Action {
    Action {
        key,
        state,
        title: String::new(),
        since_ms: now_ms() + 60_000,
        said: String::new(),
        output: String::new(),
        step: None,
    }
}

fn disabled(harness: &egui_kittest::Harness<'static, Bench>, label: &str) -> bool {
    harness
        .get_by_role_and_label(Role::Button, label)
        .accesskit_node()
        .is_disabled()
}

#[test]
fn a_button_says_which_pieces_of_its_part_to_draw() {
    // Live run 7's Request variant: one more tile, never all six again.
    let yaml = REGENERATE.replace(
        "prompt: \"Draw it again\", label: \"Regenerate icon\"",
        "prompt: \"A mossy one\", label: \"Add one\", pieces: add",
    );
    let mut h = harness(&yaml, FakeHost::brand(), None);
    h.get_by_label("Add one").click();
    h.run_ok();
    h.get_by_label("Regenerate logo").click();
    h.run_ok();
    let out = h.state_mut().taken();
    let pieces: Vec<Option<&str>> = out
        .invokes
        .iter()
        .map(|ask| ask.pieces.as_deref())
        .collect();
    assert_eq!(pieces, [Some("add"), None]);
}

#[test]
fn a_fixed_context_button_starts_once_and_shows_its_work_beside_the_others() {
    let mut h = harness(REGENERATE, FakeHost::brand(), None);
    h.get_by_label("Regenerate logo").click();
    h.run_ok();
    // A second press while it starts asks nothing more.
    assert!(disabled(&h, "Regenerate logo"));
    assert!(h.query_by_label(STARTING).is_some());
    h.get_by_label("Regenerate logo").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.invokes.len(), 1);
    let asked = &out.invokes[0];
    assert_eq!(asked.items, [LOGO]);
    assert_eq!(asked.slot.as_deref(), Some("content"));
    assert!(asked.only);
    assert_eq!(asked.prompt, "Draw it again");
    assert_eq!(asked.key(), key(LOGO));
    // The other asset's button goes on its own.
    assert!(!disabled(&h, "Regenerate icon"));
    // The host hears of it: running, with a Stop.
    h.state_mut().host.actions = vec![action(key(LOGO), ActionState::Running)];
    h.state_mut().view.refresh();
    h.run_ok();
    assert!(h.query_by_label(RUNNING).is_some());
    assert!(disabled(&h, "Regenerate logo"));
    h.get_by_role_and_label(Role::Button, STOP).click();
    h.run_ok();
    assert_eq!(h.state_mut().taken().stops, [key(LOGO)]);
    // Ended, it is on again and says how it went.
    for (state, word) in [
        (ActionState::Done, DONE),
        (
            ActionState::Failed {
                reason: "no model".into(),
            },
            FAILED,
        ),
        (ActionState::Stopped, STOPPED),
    ] {
        h.state_mut().host.actions = vec![action(key(LOGO), state)];
        h.run_ok();
        assert!(h.query_by_label(word).is_some(), "{word}");
        assert!(!disabled(&h, "Regenerate logo"));
    }
    // An agent waiting on the user says where, and can be stopped.
    h.state_mut().host.actions = vec![action(key(ICON), ActionState::Waiting)];
    h.run_ok();
    assert!(h.query_by_label(WAITING_YOU).is_some());
    assert!(disabled(&h, "Regenerate icon"));
}

#[test]
fn a_press_the_host_never_heard_of_is_let_go() {
    let pressed = |at: u64| {
        let mut saved = ViewState::default();
        saved.components.insert(
            "logo/ctl.invoke".into(),
            json!({"pressed": {"key": key(LOGO), "at": at}}),
        );
        saved
    };
    // Long ago: the button is on again.
    let h = harness(REGENERATE, FakeHost::brand(), Some(pressed(0)));
    assert!(!disabled(&h, "Regenerate logo"));
    // A moment ago, with only an older state reported: still starting.
    let mut host = FakeHost::brand();
    let mut old = action(key(LOGO), ActionState::Done);
    old.since_ms = 1;
    host.actions = vec![old];
    let h = harness(REGENERATE, host, Some(pressed(now_ms())));
    assert!(h.query_by_label(STARTING).is_some());
}

/// A request box on the logo's card, with `input` as its `input` param and
/// `prompt` as its template.
fn request_panel(input: &str, prompt: &str) -> String {
    format!(
        r#"
panel_id: ask
title: Ask
layout: main
components:
  - slot: main
    component: view.item_card
    bind: {{ item: "brand_asset/logo" }}
    controllers: [{{ pack: ctl.invoke, agent: maker, label: "Send", input: {input}, prompt: "{prompt}" }}]
"#
    )
}

/// Type `text` into the request box labelled `label`.
fn type_request(h: &mut egui_kittest::Harness<'static, Bench>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_ok();
    h.get_by_label(label).type_text(text);
    h.run_ok();
}

#[test]
fn a_request_box_sends_what_the_user_typed_where_the_prompt_says() {
    // The magic-demo Gameplay panel had four buttons with fixed prompts
    // and nowhere to say what to build.
    let yaml = request_panel(
        "{ placeholder: What to change }",
        "For {{item.title}}: {{input}}",
    );
    let mut h = harness(&yaml, FakeHost::brand(), None);
    // Nothing typed: off, saying why.
    assert!(disabled(&h, "Send"));
    assert!(h.query_by_label(TYPE_FIRST).is_some());
    type_request(&mut h, "What to change", "  a bluer sky ");
    assert!(!disabled(&h, "Send"));
    assert!(h.query_by_label(TYPE_FIRST).is_none());
    h.get_by_label("Send").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.invokes.len(), 1, "{:?}", out.errors);
    let asked = &out.invokes[0];
    assert_eq!(asked.prompt, "For Primary logo: a bluer sky");
    assert_eq!(asked.typed.as_deref(), Some("a bluer sky"));
    assert_eq!(asked.items, [LOGO]);
    // Sent, the box is empty for the next request: once the work ended,
    // the button is off again until something is typed.
    let done = ActionKey::agent("maker", vec![LOGO.to_owned()], None);
    h.state_mut().host.actions = vec![action(done, ActionState::Done)];
    h.state_mut().view.refresh();
    h.run_ok();
    assert!(disabled(&h, "Send"));
    assert!(h.query_by_label(TYPE_FIRST).is_some());
}

#[test]
fn what_is_typed_in_a_request_box_is_kept_with_the_panel() {
    let yaml = request_panel("{}", "{{input}}");
    let mut saved = ViewState::default();
    saved
        .components
        .insert("main/ctl.invoke".into(), json!({"input": "double jump"}));
    let mut h = harness(&yaml, FakeHost::brand(), Some(saved));
    // What was typed before the panel was closed is still there to send.
    assert!(!disabled(&h, "Send"));
    h.get_by_label("Send").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.invokes[0].prompt, "double jump");
}

#[test]
fn enter_in_a_one_line_request_box_sends_only_when_the_button_is_on() {
    let yaml = request_panel("{ multiline: false }", "{{input}}");
    let mut h = harness(&yaml, FakeHost::brand(), None);
    // Enter with nothing typed sends nothing.
    h.get_by_label(REQUEST_HINT).focus();
    h.run_ok();
    h.key_press(egui::Key::Enter);
    h.run_ok();
    assert!(h.state_mut().taken().invokes.is_empty());
    type_request(&mut h, REQUEST_HINT, "faster run");
    h.key_press(egui::Key::Enter);
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.invokes.len(), 1, "{:?}", out.errors);
    assert_eq!(out.invokes[0].prompt, "faster run");
    // While that work starts, Enter on more text asks nothing more.
    type_request(&mut h, REQUEST_HINT, "and a dash");
    h.key_press(egui::Key::Enter);
    h.run_ok();
    assert!(h.state_mut().taken().invokes.is_empty());
}

#[test]
fn an_optional_request_box_sends_with_nothing_typed() {
    let yaml = request_panel("{ optional: true }", "Redo{{#input}}: {{input}}{{/input}}");
    let mut h = harness(&yaml, FakeHost::brand(), None);
    assert!(!disabled(&h, "Send"));
    assert!(h.query_by_label(TYPE_FIRST).is_none());
    h.get_by_label("Send").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.invokes.len(), 1, "{:?}", out.errors);
    assert_eq!(out.invokes[0].prompt, "Redo");
    assert_eq!(out.invokes[0].typed.as_deref(), Some(""));
}

#[test]
fn a_panel_only_looked_at_selects_and_draws_what_would_act_off() {
    // A proposal's draft: drawn with the real items, to look around in.
    let mut h = harness(SELECTED, FakeHost::brand(), None);
    h.state_mut().view.set_look_only(true);
    h.run_ok();
    // Picking a row still selects it, and the card beside it follows.
    h.get_by_role_and_label(Role::Button, "Primary logo")
        .click();
    h.run_ok();
    assert_eq!(h.state().view.view_state().selected("asset"), [LOGO]);
    // Every agent button is off, whatever is selected, and says why once
    // for its row.
    for label in ["Redo", "Scoped", "Listed"] {
        assert!(disabled(&h, label), "{label}");
    }
    assert!(h.query_all_by_label(crate::panel::LOOK_ONLY).count() >= 1);
    // Nothing a press would have asked leaves the panel.
    let out = h.state_mut().taken();
    assert!(out.invokes.is_empty() && out.submissions.is_empty());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    // Looked at no longer, its buttons work again.
    h.state_mut().view.set_look_only(false);
    h.run_ok();
    assert!(!disabled(&h, "Redo"));
    assert!(h.query_by_label(crate::panel::LOOK_ONLY).is_none());
    h.get_by_label("Redo").click();
    h.run_ok();
    assert_eq!(h.state_mut().taken().invokes.len(), 1);
}

#[test]
fn what_only_looks_keeps_selections_and_drops_what_would_act() {
    use crate::pack::{PackOutput, SelectionWrite, acts};
    use panel_spec::slice::{Mutation, SelectionValue};
    let write = SelectionWrite {
        name: "asset".to_owned(),
        value: SelectionValue::Items {
            items: vec![LOGO.to_owned()],
        },
    };
    let acting = PackOutput {
        mutations: vec![Mutation::Annotate {
            item: LOGO.to_owned(),
            note: "bluer".to_owned(),
            region: None,
        }],
        selection_writes: vec![write.clone()],
        invoke: Some(InvokeRequest::default()),
        run: Some(RunRequest {
            command: "command/build".to_owned(),
            component: String::new(),
        }),
        stop: Some(key(LOGO)),
        recheck: Some("maker".to_owned()),
        ..PackOutput::default()
    };
    let looked = acting.looking();
    assert_eq!(
        looked,
        PackOutput {
            selection_writes: vec![write],
            ..PackOutput::default()
        }
    );
    // By its catalog entry: what selects, moves the view or plays only
    // looks; what edits, makes, asks an agent or runs acts.
    let catalog = panel_spec::Catalog::builtin();
    for (pack, acting) in [
        ("ctl.select", false),
        ("ctl.navigate", false),
        ("ctl.transport", false),
        ("ctl.select_region", false),
        ("ctl.field_edit", true),
        ("ctl.create", true),
        ("ctl.copy", true),
        ("ctl.invoke", true),
        ("ctl.run", true),
        ("ctl.web_bridge", true),
    ] {
        assert_eq!(acts(&catalog.packs[pack]), acting, "{pack}");
    }
}

#[test]
fn a_button_with_no_request_box_types_nothing() {
    let mut h = harness(REGENERATE, FakeHost::brand(), None);
    h.get_by_label("Regenerate logo").click();
    h.run_ok();
    assert_eq!(h.state_mut().taken().invokes[0].typed, None);
    // An `input` that is no object (a spec the check never saw) is none.
    let yaml = request_panel("yes", "Go").replace("label: \"Send\"", "label: \"Go\"");
    let mut h = harness(&yaml, FakeHost::brand(), None);
    h.get_by_label("Go").click();
    h.run_ok();
    assert_eq!(h.state_mut().taken().invokes[0].typed, None);
}

const SELECTED: &str = r#"
panel_id: pick
title: Pick
layout: { split: { direction: horizontal, a: list, b: details } }
selections:
  asset: { kind: brand_asset }
  other: { }
header:
  - controllers: [{ pack: ctl.invoke, agent: maker, item: $asset, label: "Redo", prompt: "Redo {{item.title}}{{^item.approved}} (not approved yet){{/item.approved}}" }]
  - controllers: [{ pack: ctl.invoke, agent: maker, item: $other, label: "Other", prompt: "Other" }]
  - controllers: [{ pack: ctl.invoke, agent: maker, label: "Scoped", prompt: "{{selection.asset.title}} / {{slot.details.type}} / {{#selection.other}}some{{/selection.other}}{{^selection.other}}none{{/selection.other}}" }]
  - controllers: [{ pack: ctl.invoke, agent: maker, label: "Broken", prompt: "{{item.nope}}" }]
  - controllers: [{ pack: ctl.invoke, agent: maker, label: "Listed", prompt: "{{#slot.list}}{{title}}; {{/slot.list}}" }]
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: details
    component: view.item_card
    bind: { item: $asset }
"#;

#[test]
fn a_selection_button_renders_its_template_from_what_is_selected() {
    let mut h = harness(SELECTED, FakeHost::brand(), None);
    assert!(h.query_by_label("Select a brand asset first").is_some());
    assert!(h.query_by_label(SELECT_ONE).is_some());
    assert!(disabled(&h, "Redo"));
    h.get_by_role_and_label(Role::Button, "Primary logo")
        .click();
    h.run_ok();
    h.get_by_label("Redo").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.invokes.len(), 1);
    assert_eq!(out.invokes[0].items, [LOGO]);
    // One click: the template rendered from the logo's fields, its unset
    // `approved` taking the inverted branch.
    assert_eq!(
        out.invokes[0].prompt,
        "Redo Primary logo (not approved yet)"
    );
    assert!(out.invokes[0].only);
    assert_eq!(out.invokes[0].slot, None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
}

#[test]
fn a_template_sees_the_selections_and_the_other_components() {
    let mut h = harness(SELECTED, FakeHost::brand(), None);
    h.get_by_role_and_label(Role::Button, "App icon").click();
    h.run_ok();
    h.get_by_label("Scoped").click();
    h.run_ok();
    h.get_by_label("Listed").click();
    h.run_ok();
    let out = h.state_mut().taken();
    let prompts: Vec<&str> = out.invokes.iter().map(|ask| ask.prompt.as_str()).collect();
    assert_eq!(
        prompts,
        [
            "App icon / icon / none",
            "Honolulu shoreline reference; App icon; Primary logo; "
        ]
    );
    assert!(out.errors.is_empty(), "{:?}", out.errors);
}

#[test]
fn a_template_naming_what_the_panel_hasnt_errors_at_the_press_and_starts_nothing() {
    let mut h = harness(SELECTED, FakeHost::brand(), None);
    h.get_by_label("Broken").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert!(out.invokes.is_empty());
    assert_eq!(out.errors.len(), 1, "{:?}", out.errors);
    assert_eq!(out.errors[0].code, panel_spec::ErrorCode::TemplateError);
    assert!(
        out.errors[0].message.contains("{{item.nope}}"),
        "{}",
        out.errors[0].message
    );
    assert_eq!(out.errors[0].at.panel.as_deref(), Some("pick"));
    assert_eq!(out.errors[0].at.component.as_deref(), Some("header[3]"));
    // Nothing started: the button is on, and says nothing is starting.
    assert!(!disabled(&h, "Broken"));
    assert!(h.query_by_label(STARTING).is_none());
}

/// A list that picks into `asset`, and two buttons that copy for their
/// agent: what is picked, and a fixed item.
const COPYING: &str = r#"
panel_id: copying
title: Copying
layout: { single: list }
selections:
  asset: { kind: brand_asset }
header:
  - controllers: [{ pack: ctl.invoke, agent: maker, copy: $asset, label: "Make a variant", prompt: "Make a variant of what is copied" }]
  - controllers: [{ pack: ctl.invoke, agent: maker, copy: "brand_asset/icon", label: "From the icon", prompt: "Make one from the icon" }]
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: asset }]
"#;

#[test]
fn a_button_hands_its_agent_what_it_copies_and_is_off_with_nothing_to_copy() {
    let mut h = harness(COPYING, FakeHost::brand(), None);
    // Nothing picked: the button that copies the selection is off.
    assert!(h.query_by_label(NOTHING_COPIED).is_some());
    assert!(disabled(&h, "Make a variant"));
    // A fixed item is copied whatever is picked, beside what the button
    // works on (here the list's items, as any button with no item).
    h.get_by_label("From the icon").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.invokes.len(), 1);
    assert_eq!(out.invokes[0].copy, [ICON]);
    assert!(!out.invokes[0].items.contains(&String::new()));
    // Picked, the selection is what it copies.
    h.get_by_role_and_label(Role::Button, "Primary logo")
        .click();
    h.run_ok();
    assert!(h.query_by_label(NOTHING_COPIED).is_none());
    h.get_by_label("Make a variant").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.invokes.len(), 1);
    assert_eq!(out.invokes[0].copy, [LOGO]);
    assert_eq!(out.invokes[0].prompt, "Make a variant of what is copied");
    // A button that copies none hands none.
    let mut plain = harness(SELECTED, FakeHost::brand(), None);
    plain.get_by_label("Listed").click();
    plain.run_ok();
    assert!(plain.state_mut().taken().invokes[0].copy.is_empty());
}

#[test]
fn a_button_with_no_template_is_off_and_says_so() {
    let yaml = SELECTED.replace(r#", prompt: "Other""#, "");
    let h = harness(&yaml, FakeHost::brand(), None);
    assert!(disabled(&h, "Other"));
    assert!(h.query_by_label(NO_PROMPT).is_some());
}

const RUNNER: &str = r#"
panel_id: runner
title: Runner
layout: { single: c }
header:
  - controllers: [{ pack: ctl.create, kind: brand_asset, label: "New" }]
  - component: view.agent_status
    bind: { item: "agent/brand-asset-maker" }
  - controllers: [{ pack: ctl.run, command: "command/test", label: "Test" }]
  - controllers: [{ pack: ctl.invoke, agent: maker, item: "brand_asset/logo", prompt: "Go", label: "Ask" }]
components:
  - slot: c
    component: view.command
    bind: { item: "command/test" }
"#;

fn runner_host() -> FakeHost {
    let mut host = FakeHost::brand();
    let command = item(
        "command",
        "test",
        json!({"title": "Run the tests", "argv": ["cargo", "test"]}),
    );
    host.items.insert(command.key.clone(), command);
    host
}

#[test]
fn a_run_button_waits_runs_and_stops_and_its_command_says_so() {
    let mut h = harness(RUNNER, runner_host(), None);
    let test = ActionKey::command("command/test");
    h.get_by_label("Test").click();
    h.run_ok();
    assert!(h.query_by_label(STARTING).is_some());
    assert_eq!(h.state_mut().taken().runs.len(), 1);
    h.state_mut().host.actions = vec![action(test.clone(), ActionState::Waiting)];
    h.state_mut().view.refresh();
    h.run_ok();
    assert!(h.query_by_label(WAITING_APPROVAL).is_some());
    assert!(h.query_by_label("Waiting for approval").is_some());
    h.get_by_role_and_label(Role::Button, STOP).click();
    h.run_ok();
    assert_eq!(h.state_mut().taken().stops, std::slice::from_ref(&test));
    h.state_mut().host.actions = vec![action(test, ActionState::Running)];
    h.state_mut().view.refresh();
    h.run_ok();
    assert!(h.query_all_by_label(RUNNING).count() == 2);
}

#[test]
fn a_header_run_button_says_what_happened_beside_it() {
    // Issue #268: a run too short to see left a button that seemed to do
    // nothing. Its line stays once it ended.
    let test = ActionKey::command("command/test");
    let ended = |state: ActionState, said: &str| {
        let mut host = runner_host();
        host.actions = vec![Action {
            said: said.to_owned(),
            ..action(test.clone(), state)
        }];
        harness(RUNNER, host, None)
    };
    let mut h = ended(ActionState::Done, "Passed in under a second");
    // Beside the header button, and on the card under its status.
    assert_eq!(h.query_all_by_label("Passed in under a second").count(), 2);
    assert!(h.query_by_label(DONE).is_none());
    let long = format!("Build failed: {}", "x".repeat(120));
    h = ended(ActionState::Failed { reason: "x".into() }, &long);
    let shown = said_short(&long);
    assert!(shown.ends_with('…') && shown.chars().count() == SAID_CHARS + 1);
    assert_eq!(
        h.query_all_by_label(&long).count(),
        1,
        "the card says it whole"
    );
    h.get_by_label(&shown).hover();
    h.run_ok();
    assert_eq!(
        h.query_all_by_label(&long).count(),
        2,
        "and the button on hover"
    );
    assert_eq!(said_short("Built in 12 s"), "Built in 12 s");
    // A host that says nothing more: its state in one word.
    let h = ended(ActionState::Done, "");
    assert!(h.query_by_label(DONE).is_some());
}

#[test]
fn header_buttons_share_a_row_and_a_status_keeps_its_own_line() {
    let h = harness(RUNNER, runner_host(), None);
    let top = |label: &str| {
        h.get_by_role_and_label(Role::Button, label)
            .accesskit_node()
            .raw_bounds()
            .unwrap()
            .y0
    };
    assert!(top("Ask") > top("New"), "the status line is between them");
    assert!((top("Test") - top("Ask")).abs() < 1.0, "one row");
}

#[test]
fn an_agents_status_and_its_items_show_its_work() {
    let mut host = FakeHost::brand();
    host.actions = vec![
        action(
            ActionKey::agent("brand-asset-maker", vec![LOGO.into()], None),
            ActionState::Running,
        ),
        action(
            ActionKey::command("brand_asset/honolulu"),
            ActionState::Waiting,
        ),
    ];
    let yaml = r#"
panel_id: board
title: Board
layout: { split: { direction: horizontal, a: list, b: tiles } }
header:
  - component: view.agent_status
    bind: { item: "agent/brand-asset-maker" }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
  - slot: tiles
    component: view.gallery
    bind: { items: [brand_asset] }
"#;
    let h = harness(yaml, host, None);
    assert!(h.query_by_label("running").is_some());
    assert!(h.query_by_label("Working on brand_asset/logo").is_some());
    let running = format!("Primary logo ({})", crate::views::RUNNING_BADGE);
    assert_eq!(h.query_all_by_label(&running).count(), 2, "row and tile");
    assert_eq!(h.query_all_by_label("App icon").count(), 2, "not busy");
    let shore = format!(
        "Honolulu shoreline reference ({})",
        crate::views::RUNNING_BADGE
    );
    assert_eq!(h.query_all_by_label(&shore).count(), 2, "a run on it too");
}

#[test]
fn a_narrow_header_row_wraps_its_buttons_onto_the_next_line() {
    let yaml = RUNNER.replace("label: \"Ask\"", "label: \"Ask the maker\"");
    let h = panel_harness(view_of(&yaml, None), runner_host(), egui::vec2(90.0, 600.0));
    let at = |label: &str| {
        let bounds = h
            .get_by_role_and_label(Role::Button, label)
            .accesskit_node()
            .raw_bounds()
            .unwrap();
        (bounds.x0, bounds.y0)
    };
    let (test_x, test_y) = at("Test");
    let (ask_x, ask_y) = at("Ask the maker");
    assert!(ask_y > test_y, "wrapped: {test_y} then {ask_y}");
    assert!((ask_x - test_x).abs() < 1.0, "at the row's left edge");
}

#[test]
fn a_run_with_nothing_to_run_has_no_state() {
    let yaml = RUNNER.replace(", command: \"command/test\"", "");
    let h = harness(&yaml, runner_host(), None);
    assert!(h.query_by_label(NOTHING_TO_RUN).is_some());
}

#[test]
fn an_agent_button_no_model_runs_is_off_with_why_and_asks_again_on_a_press() {
    let mut host = FakeHost::brand();
    host.unavailable
        .insert("maker".into(), "no model you set up handles image/*".into());
    let mut h = harness(REGENERATE, host, None);
    assert!(disabled(&h, "Regenerate logo"));
    // Both buttons ask the same agent: both say why.
    let said = h.query_all_by_label_contains("Can't run: no model you set up handles image/*");
    assert_eq!(said.count(), 2);
    // One Check again for the one agent (live run 12's header had two),
    // frame after frame.
    for _ in 0..2 {
        assert_eq!(h.query_all_by_label(CHECK_AGAIN).count(), 1);
        h.run_ok();
    }
    h.get_by_label("Regenerate logo").click();
    h.run_ok();
    assert!(h.state_mut().taken().invokes.is_empty());
    h.query_all_by_label(CHECK_AGAIN).next().unwrap().click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.rechecks, ["maker"]);
    assert!(out.invokes.is_empty());
}

#[test]
fn a_run_button_whose_program_is_missing_is_off_with_why_and_asks_again_on_a_press() {
    let mut host = runner_host();
    host.unavailable
        .insert("command/test".into(), "cargo isn't installed".into());
    let mut h = harness(RUNNER, host, None);
    assert!(disabled(&h, "Test"));
    assert!(
        h.query_by_label_contains("Can't run: cargo isn't installed")
            .is_some()
    );
    h.get_by_label("Test").click();
    h.run_ok();
    assert!(h.state_mut().taken().runs.is_empty());
    h.get_by_role_and_label(Role::Button, CHECK_AGAIN).click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(out.rechecks, ["command/test"]);
    assert!(out.runs.is_empty());
}

/// An agent's button above a table that picks the asset it works on, as
/// an arrangement's `action` area compiles it: with `rest` among its
/// params.
fn make_panel(rest: &str) -> String {
    format!(
        "panel_id: make\ntitle: Make\nlayout: {{ single: list }}\nselections:\n  asset: {{ kind: brand_asset, default: first }}\nheader:\n  - controllers: [{{ pack: ctl.invoke, agent: maker, item: $asset, prompt: \"Work on {{{{item.title}}}}.\", label: Generate picture{rest} }}]\ncomponents:\n  - slot: list\n    component: view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: [title] }}\n    controllers: [{{ pack: ctl.select, into: asset }}]\n"
    )
}

/// The make button with the agent standing at `state`, its newest task
/// titled `title` when the host knows it.
fn standing_at(
    state: Option<ActionState>,
    title: Option<&str>,
) -> egui_kittest::Harness<'static, Bench> {
    let mut host = FakeHost::brand();
    host.agents
        .extend(state.map(|state| ("maker".to_owned(), state)));
    host.agent_tasks
        .extend(title.map(|title| ("maker".to_owned(), title.to_owned())));
    harness(&make_panel(", status: true"), host, None)
}

#[test]
fn a_make_button_says_where_its_agent_stands_when_its_own_work_is_not_going() {
    // Nothing known of the agent: the button alone.
    let h = standing_at(None, None);
    assert!(!disabled(&h, "Generate picture"));
    for words in [
        BUSY_ELSEWHERE,
        LAST_DONE,
        LAST_FAILED,
        LAST_STOPPED,
        WAITING_YOU,
    ] {
        assert!(h.query_by_label(words).is_none(), "{words}");
    }
    // Each way it can stand, with no title for its task: a line of its
    // own. The button stays on: what it starts is its own work.
    let failed = ActionState::Failed {
        reason: "The model refused the picture.".into(),
    };
    for (state, words) in [
        (ActionState::Running, BUSY_ELSEWHERE),
        (ActionState::Starting, BUSY_ELSEWHERE),
        (ActionState::Waiting, WAITING_YOU),
        (ActionState::Done, LAST_DONE),
        (failed.clone(), LAST_FAILED),
        (ActionState::Stopped, LAST_STOPPED),
    ] {
        let h = standing_at(Some(state), None);
        assert!(h.query_by_label(words).is_some(), "{words}");
        assert!(!disabled(&h, "Generate picture"), "{words}");
        // Its work is not this button's to stop.
        assert!(h.query_by_label(STOP).is_none(), "{words}");
    }
    // With its task's title, the task is named after how it stands.
    for (state, words) in [
        (ActionState::Running, "Working: Draw the logo"),
        (ActionState::Waiting, "Waiting for you: Draw the logo"),
        (ActionState::Done, "Done: Draw the logo"),
        (failed.clone(), "Failed: Draw the logo"),
        (ActionState::Stopped, "Stopped: Draw the logo"),
    ] {
        let h = standing_at(Some(state), Some("Draw the logo"));
        assert!(h.query_by_label(words).is_some(), "{words}");
    }
    // Why it failed is on hover, and only then.
    let mut h = standing_at(Some(failed), Some("Draw the logo"));
    assert!(h.query_by_label("The model refused the picture.").is_none());
    h.get_by_label("Failed: Draw the logo").hover();
    h.run_ok();
    assert!(h.query_by_label("The model refused the picture.").is_some());
}

#[test]
fn a_button_s_own_work_is_said_before_where_its_agent_stands() {
    // Its own press is going: that, with its Stop, and nothing of the
    // agent's other work.
    let mut host = FakeHost::brand();
    host.agents.insert("maker".into(), ActionState::Done);
    host.agent_tasks
        .insert("maker".into(), "Draw the icon".into());
    let own = ActionKey::agent("maker", vec!["brand_asset/honolulu".into()], None);
    host.actions = vec![action(own, ActionState::Running)];
    let h = harness(&make_panel(", status: true"), host, None);
    assert!(h.query_by_label(RUNNING).is_some());
    assert!(h.query_by_label(STOP).is_some());
    assert!(h.query_by_label("Done: Draw the icon").is_none());
}

#[test]
fn a_button_not_told_to_says_nothing_of_its_agent() {
    // A panel file from before, or a piece's own button: as it was.
    for rest in ["", ", status: false"] {
        let mut host = FakeHost::brand();
        host.agents.insert("maker".into(), ActionState::Running);
        host.agent_tasks
            .insert("maker".into(), "Draw the icon".into());
        let h = harness(&make_panel(rest), host, None);
        assert!(
            h.query_by_label("Working: Draw the icon").is_none(),
            "{rest}"
        );
        assert!(h.query_by_label(BUSY_ELSEWHERE).is_none(), "{rest}");
        assert!(!disabled(&h, "Generate picture"), "{rest}");
    }
}
