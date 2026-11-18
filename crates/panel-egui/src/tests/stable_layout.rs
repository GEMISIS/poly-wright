//! The demo's Implement the Game panel: a code editor over a strip of a
//! command's card and its log. When the command's run ended, its card
//! grew with its status and errors, the split re-sized its bottom pane by
//! it, and the editor above jumped. Output that arrives now scrolls in
//! its pane: nothing already on screen moves.

use egui_kittest::kittest::Queryable;
use panel_spec::slice::Mutation;

use super::*;

/// The sizes the owner looks at.
const SIZES: [egui::Vec2; 2] = [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)];

/// The panel: the editor template, a code editor in its main area, the
/// check's card and log in its bottom strip.
const IMPLEMENT: &str = r#"
panel_id: implement
title: "Implement the Game"
layout:
  template: editor
  main: code
  bottom: [check, checklog]
components:
  - slot: code
    component: view.text_doc
    bind: { item: note/code }
    props: { field: text }
    controllers: [ctl.text_edit]
  - slot: check
    component: view.command
    bind: { item: command/check }
    controllers: [ctl.run]
  - slot: checklog
    component: view.log
    bind: { log: { item: command/check, limit: 50 } }
"#;

/// The host before the check ever ran: the code, and the command.
fn host() -> FakeHost {
    let mut host = FakeHost::default();
    let code: String = (1..=80).map(|n| format!("var line_{n} = {n}\n")).collect();
    host.items.insert(
        "note/code".into(),
        item("note", "code", json!({"title": "player.gd", "text": code})),
    );
    host.items.insert(
        "command/check".into(),
        item(
            "command",
            "check",
            json!({"title": "Check", "argv": ["godot", "--headless", "--quit"]}),
        ),
    );
    host.log.push(entry(
        1,
        Mutation::SetField {
            item: "command/check".into(),
            path: "/title".into(),
            value: json!("Check"),
        },
    ));
    host
}

/// Where the things that must not move are: the code's input, and the
/// check's Run button.
fn places(harness: &Harness<'static, Bench>) -> (egui::Rect, egui::Rect) {
    let code = harness.get_by_role(egui::Role::TextInput).rect();
    let run = harness
        .get_by_role_and_label(egui::Role::Button, "Run")
        .rect();
    (code, run)
}

/// The run ends, with its errors and its log, and the log gains its entry.
fn run_ends(harness: &mut Harness<'static, Bench>) {
    let bench = harness.state_mut();
    let check = bench.host.items.get_mut("command/check").unwrap();
    check.fields.insert(
        "last_run".into(),
        json!({
            "status": "failed", "exit": 1,
            "ended": "2026-11-07T10:00:00+00:00",
            "errors": ["ERROR: No loader found for resource: res://art/hero.png",
                       "SCRIPT ERROR: Invalid assignment of property 'loop'.",
                       "ERROR: third"],
            "log": "Godot Engine v4\nERROR: No loader found\nERROR: third"
        }),
    );
    bench.host.log.push(entry(
        2,
        Mutation::SetField {
            item: "command/check".into(),
            path: crate::views::log::LAST_RUN.into(),
            value: json!({"status": "failed", "exit": 1, "errors": ["a", "b", "c"]}),
        },
    ));
    bench.view.refresh();
    harness.run_ok();
}

#[test]
fn a_runs_output_arriving_moves_nothing_already_on_screen() {
    for size in SIZES {
        let mut harness = panel_harness(view_of(IMPLEMENT, None), host(), size);
        assert!(
            harness
                .query_by_label(crate::views::status::NEVER_RUN)
                .is_some()
        );
        let (code, run) = places(&harness);
        run_ends(&mut harness);
        // The output is there to read...
        assert!(
            harness.query_by_label("Failed: 3 error lines").is_some(),
            "at {size:?}"
        );
        assert!(
            harness
                .query_by_label("Godot Engine v4\nERROR: No loader found\nERROR: third")
                .is_some()
        );
        assert!(
            harness
                .query_by_label_contains("ran command/check: failed, exit 1, 3 errors")
                .is_some()
        );
        // ...and nothing moved for it.
        let (code_after, run_after) = places(&harness);
        assert!(
            (code_after.min - code.min).length() < 0.5
                && (code_after.max - code.max).length() < 0.5,
            "at {size:?} the code moved from {code:?} to {code_after:?}"
        );
        assert!(
            (run_after.min - run.min).length() < 0.5,
            "at {size:?} the Run button moved from {run:?} to {run_after:?}"
        );
    }
}

/// The check's run going, with `output` printed so far, on its step
/// `step` of three.
fn going(harness: &mut Harness<'static, Bench>, output: &str, step: Option<usize>) {
    let bench = harness.state_mut();
    bench.host.actions = vec![panel_spec::Action {
        key: panel_spec::ActionKey::command("command/check"),
        state: panel_spec::ActionState::Running,
        title: "Check".into(),
        since_ms: 0,
        said: String::new(),
        output: output.to_owned(),
        step: step.map(|at| panel_spec::RunStep {
            at,
            of: 3,
            argv: "godot --headless --import".into(),
        }),
    }];
    bench.view.refresh();
    harness.run_ok();
}

#[test]
fn output_arriving_while_a_run_goes_moves_nothing_either() {
    // Issue #284: the card shows what a run prints as it prints it, in the
    // block that holds the finished run's, so nothing moves for it.
    for size in SIZES {
        let mut harness = panel_harness(view_of(IMPLEMENT, None), host(), size);
        let (code, run) = places(&harness);
        let moved = |harness: &Harness<'static, Bench>, when: &str| {
            let (code_now, run_now) = places(harness);
            assert!(
                (code_now.min - code.min).length() < 0.5
                    && (code_now.max - code.max).length() < 0.5
                    && (run_now.min - run.min).length() < 0.5,
                "at {size:?} {when}: {code_now:?} {run_now:?}"
            );
        };
        going(&mut harness, "", None);
        assert!(
            harness
                .query_by_label(crate::views::status::RUNNING_NO_OUTPUT)
                .is_some()
        );
        moved(&harness, "running with nothing printed");
        let lines: Vec<String> = (1..=30).map(|n| format!("Importing asset {n}")).collect();
        going(&mut harness, &lines.join("\n"), Some(1));
        assert!(
            harness
                .query_by_label("Step 1 of 3: godot --headless --import")
                .is_some()
        );
        assert!(harness.query_by_label(&lines.join("\n")).is_some());
        moved(&harness, "running with output");
        harness.state_mut().host.actions.clear();
        run_ends(&mut harness);
        moved(&harness, "ended");
    }
}

#[test]
fn the_logs_list_takes_its_pane_and_a_new_entry_does_not_grow_it() {
    let mut harness = panel_harness(view_of(IMPLEMENT, None), host(), SIZES[0]);
    let before = harness.get_by_role(egui::Role::ListItem).rect();
    run_ends(&mut harness);
    // The newest entry is where the first was; the one before it is
    // under it, a row (and the list's spacing) down, in the same list.
    let entries: Vec<egui::Rect> = harness
        .query_all_by_role(egui::Role::ListItem)
        .map(|node| node.rect())
        .collect();
    assert_eq!(entries.len(), 2);
    assert!((entries[0].top() - before.top()).abs() < 0.5, "{entries:?}");
    let down = entries[1].top() - before.top();
    let row = crate::views::log::ROW;
    assert!((row..row + 16.0).contains(&down), "{entries:?}");
}
