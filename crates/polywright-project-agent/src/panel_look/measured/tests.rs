//! What was measured holds in the verdict, whatever the vision model said.

use super::*;

/// A diagram beside a list.
const ARCH: &str = "panel_id: arch
title: Architecture
layout: { split: { direction: horizontal, ratio: 0.62, a: flow, b: list } }
components:
  - slot: flow
    component: view.diagram
    bind: { item: \"file/docs/arch.md\", asset: content }
  - slot: list
    component: view.table
    bind: { items: [shot] }
";

/// The panel's spec.
fn arch() -> PanelSpec {
    panel_spec::yaml::parse_panel(ARCH).unwrap()
}

/// A verdict that found nothing blocking, with `polish`.
fn good(polish: Vec<LookFinding>) -> LookVerdict {
    LookVerdict {
        hash: "h".to_owned(),
        judged: Judged::Good,
        problems: Vec::new(),
        polish,
        summary: "Looks right.".to_owned(),
        round: 1,
        repairing: Vec::new(),
        brief: String::new(),
    }
}

/// A finding on `component` saying `problem`.
fn finding(component: &str, problem: &str) -> LookFinding {
    LookFinding {
        component: component.to_owned(),
        action: Action::Rearrange,
        pack: None,
        problem: problem.to_owned(),
        fix: "Make the diagram fit the pane on first view.".to_owned(),
        not_doable: None,
    }
}

/// The chart's cut, as the camera measures it.
fn chart(blocks: bool) -> Measured {
    Measured {
        component: "flow".to_owned(),
        words: "The chart in Flow (`flow`) is cut off: 38% of its width doesn't show across \
                when it opens."
            .to_owned(),
        fix: Some("Give `flow` the width its chart needs.".to_owned()),
        blocks,
    }
}

#[test]
fn a_cut_the_vision_model_filed_as_polish_still_sends_the_panel_back() {
    // Live run 9: the look saw the chart cut and called it polish.
    let polish = finding("flow", "The diagram is wider than its pane.");
    let cut = chart(true);
    let held = hold(good(vec![polish.clone()]), (&[&cut, &cut], true), &arch());
    assert_eq!(held.judged, Judged::Repair);
    assert_eq!(
        held.problems,
        [LookFinding {
            component: "flow".to_owned(),
            action: Action::Rearrange,
            pack: None,
            problem: cut.words.clone(),
            fix: "Give `flow` the width its chart needs.".to_owned(),
            not_doable: None,
        }]
    );
    assert_eq!(held.polish, [polish]);
    assert_eq!(held.summary, "Looks right.");
}

#[test]
fn a_cut_the_vision_model_also_reported_is_said_by_the_measure_first() {
    // Twice costs nothing; the measure's carries the numbers and the fix.
    let mut verdict = good(Vec::new());
    verdict.judged = Judged::Repair;
    let theirs = finding("flow", "The right side is cut off.");
    verdict.problems = vec![theirs.clone()];
    let cut = chart(true);
    let held = hold(verdict, (&[&cut], true), &arch());
    assert_eq!(held.judged, Judged::Repair);
    assert_eq!(held.problems.len(), 2);
    assert_eq!(held.problems[0].problem, cut.words);
    assert_eq!(held.problems[1], theirs);
}

#[test]
fn an_unrelated_blocking_finding_on_the_diagram_never_hides_its_cut() {
    // The model reported no empty state on `flow` and filed the cut as
    // polish: both are sent back, the measured cut first.
    let mut verdict = good(Vec::new());
    verdict.judged = Judged::Repair;
    let theirs = LookFinding {
        action: Action::SetProp,
        ..finding("flow", "No message says why the diagram is empty.")
    };
    verdict.problems = vec![theirs.clone()];
    let cut = chart(true);
    let held = hold(verdict, (&[&cut], true), &arch());
    assert_eq!(
        held.problems
            .iter()
            .map(|p| p.problem.as_str())
            .collect::<Vec<_>>(),
        [cut.words.as_str(), theirs.problem.as_str()]
    );
}

#[test]
fn a_chart_s_cut_wins_over_a_cut_title_on_the_same_diagram() {
    // A node's title is reported before the chart, with no fix of its own.
    let title = Measured {
        component: "flow".to_owned(),
        words: "The title of node `a` in Flow (`flow`) is cut off: 12 points of it don't show."
            .to_owned(),
        fix: None,
        blocks: true,
    };
    let cut = chart(true);
    let held = hold(good(Vec::new()), (&[&title, &cut, &title], true), &arch());
    assert_eq!(held.problems.len(), 1, "{:?}", held.problems);
    assert_eq!(held.problems[0].problem, cut.words);
    assert_eq!(
        held.problems[0].fix,
        "Give `flow` the width its chart needs."
    );
    // Alone, a title's cut is given room.
    let held = hold(good(Vec::new()), (&[&title], true), &arch());
    assert_eq!(held.problems[0].fix, ROOM);
}

#[test]
fn rearranging_an_accepted_chart_is_never_a_reason_to_send_it_back() {
    let accepted = chart(false);
    let mut verdict = good(Vec::new());
    verdict.judged = Judged::Repair;
    let rearrange = finding("flow", "The diagram is cut off on the right.");
    verdict.problems = vec![rearrange.clone()];
    let held = hold(verdict.clone(), (&[&accepted], true), &arch());
    assert_eq!(held.judged, Judged::Good);
    assert!(held.problems.is_empty());
    assert_eq!(
        held.polish[0],
        LookFinding {
            not_doable: Some(UNSHOWABLE.to_owned()),
            ..rearrange
        }
    );
    // Asking anything else of it still blocks.
    let other = LookFinding {
        action: Action::Reword,
        ..finding("flow", "Its title says Flow.")
    };
    verdict.problems = vec![other.clone()];
    let held = hold(verdict, (&[&accepted], true), &arch());
    assert_eq!((held.judged, held.problems), (Judged::Repair, vec![other]));
}

#[test]
fn an_unjudged_look_is_held_to_what_it_measured() {
    let unjudged = LookVerdict::unjudged("h", "The vision model didn't answer in time");
    let held = hold(unjudged.clone(), (&[&chart(true)], true), &arch());
    assert_eq!(held.judged, Judged::Repair);
    assert_eq!(held.problems.len(), 1);
    assert_eq!(held.summary, unjudged.summary);
    // With nothing measured it stays unjudged.
    assert_eq!(hold(unjudged.clone(), (&[], true), &arch()), unjudged);
}

#[test]
fn a_cut_pane_of_several_slots_is_on_the_panel_and_given_room() {
    let pane = Measured {
        component: "flow, list".to_owned(),
        words: "The pane of flow, list (`flow, list`) is cut off: 80 points of it don't show."
            .to_owned(),
        fix: None,
        blocks: true,
    };
    let held = hold(good(Vec::new()), (&[&pane], true), &arch());
    assert_eq!(held.judged, Judged::Repair);
    assert_eq!(held.problems.len(), 1);
    assert_eq!(held.problems[0].component, WHOLE_PANEL);
    assert_eq!(held.problems[0].fix, ROOM);
}

/// A verdict sending the panel back for `problems`.
fn repair(problems: Vec<LookFinding>) -> LookVerdict {
    LookVerdict {
        judged: Judged::Repair,
        problems,
        ..good(Vec::new())
    }
}

/// #359: "the diagram fills the whole window", on `component`.
fn too_tall(component: &str) -> LookFinding {
    finding(
        component,
        "The diagram fills the whole window; the list is below it.",
    )
}

#[test]
fn a_rearrange_on_a_chart_alone_in_its_slot_measured_whole_is_polish_with_why() {
    let held = hold(repair(vec![too_tall("flow")]), (&[], true), &arch());
    assert_eq!(held.judged, Judged::Good);
    assert!(held.problems.is_empty());
    assert_eq!(held.polish.len(), 1);
    assert_eq!(
        held.polish[0].not_doable.as_deref(),
        Some(CHART_IS_THE_VIEWS)
    );
    // A layout that never settled measured nothing: it is not taken as
    // whole, and the finding blocks.
    let moving = hold(repair(vec![too_tall("flow")]), (&[], false), &arch());
    assert_eq!(moving.judged, Judged::Repair);
    assert_eq!(moving.problems, vec![too_tall("flow")]);
    // Another action on the chart blocks as it was.
    let mut reworded = too_tall("flow");
    reworded.action = Action::SetProp;
    let held = hold(repair(vec![reworded.clone()]), (&[], true), &arch());
    assert_eq!(held.problems, vec![reworded]);
}

#[test]
fn a_rearrange_on_a_chart_measured_cut_is_held_to_the_measure() {
    // The measure blocks: its problem first, the model's kept beside it.
    let held = hold(
        repair(vec![too_tall("flow")]),
        (&[&chart(true)], true),
        &arch(),
    );
    assert_eq!(held.judged, Judged::Repair);
    assert_eq!(held.problems.len(), 2);
    assert_eq!(held.problems[0].problem, chart(true).words);
    assert_eq!(held.problems[1], too_tall("flow"));
}

#[test]
fn a_rearrange_on_a_slot_holding_a_chart_and_a_table_blocks() {
    let shared = ARCH.replace("slot: list", "slot: flow");
    let spec = panel_spec::yaml::parse_panel(&shared).unwrap();
    let held = hold(repair(vec![too_tall("flow")]), (&[], true), &spec);
    assert_eq!(held.judged, Judged::Repair);
    assert_eq!(held.problems, vec![too_tall("flow")]);
}

#[test]
fn a_rearrange_naming_a_control_under_a_whole_chart_blocks() {
    // The panel's buttons sit under the diagram, off the first screen: the
    // finding names them, as the rubric asks, and goes back to the writer
    // though the chart above was measured whole.
    let under = ARCH
        .replace("direction: horizontal", "direction: vertical")
        .replace("b: list", "b: actions")
        .replace(
            "  - slot: list\n    component: view.table\n    bind: { items: [shot] }\n",
            "  - slot: actions\n    controllers: [{ pack: ctl.create, kind: shot }]\n",
        );
    let spec = panel_spec::yaml::parse_panel(&under).unwrap();
    let buttons = finding(
        "actions",
        "The New button sits under the diagram, off the first screen.",
    );
    let held = hold(repair(vec![buttons.clone()]), (&[], true), &spec);
    assert_eq!(held.judged, Judged::Repair);
    assert_eq!(held.problems, vec![buttons]);
    assert!(held.polish.is_empty());
}

#[test]
fn a_rearrange_on_another_slot_is_untouched() {
    let held = hold(repair(vec![too_tall("list")]), (&[], true), &arch());
    assert_eq!(held.judged, Judged::Repair);
    assert_eq!(held.problems, vec![too_tall("list")]);
    assert!(held.polish.is_empty());
}

#[test]
fn a_chart_too_wide_for_the_whole_panel_is_accepted_and_the_summary_says_so() {
    let cut = Measured {
        words: "The chart in Flow (`flow`) is cut off: it needs 2400 points across, more than \
                the whole panel's 1150, so no layout shows it whole: it is accepted as it is."
            .to_owned(),
        fix: None,
        ..chart(false)
    };
    let held = hold(good(Vec::new()), (&[&cut, &cut], true), &arch());
    assert_eq!(held.judged, Judged::Good);
    assert!(held.problems.is_empty());
    assert_eq!(held.polish.len(), 1);
    assert_eq!(held.polish[0].problem, cut.words);
    assert_eq!(held.polish[0].fix, NOTHING_TO_DO);
    assert_eq!(held.summary, format!("Looks right. {}", cut.words));
    assert_eq!(held.polish_notes().len(), 1);
}
