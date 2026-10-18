//! Drawing hand-built trees, without the A2UI parser.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use polywright_a2ui::ResolvedAction;
use polywright_audio::Cue;

use super::*;
use crate::widgets::Feedback;

/// What the tree under test reads and writes.
struct Bench {
    tree: Node,
    feedback: Feedback,
    outbox: Vec<Command>,
    edits: Vec<ViewEdit>,
}

fn bench_ui(ui: &mut Ui, bench: &mut Bench) {
    let mut out = Out {
        feedback: &mut bench.feedback,
        outbox: &mut bench.outbox,
    };
    let mut ctx = TreeCtx {
        view: "v",
        edits: &mut bench.edits,
        out: &mut out,
    };
    node(ui, &bench.tree, &mut ctx);
}

fn harness(tree: Node) -> Harness<'static, Bench> {
    Harness::new_ui_state(
        bench_ui,
        Bench {
            tree,
            feedback: Feedback::default(),
            outbox: Vec::new(),
            edits: Vec::new(),
        },
    )
}

fn text(text: &str, variant: TextVariant) -> Node {
    Node::Text {
        text: text.to_string(),
        variant,
    }
}

fn every_kind() -> Node {
    Node::Column(vec![
        text("Title", TextVariant::H1),
        text("Section", TextVariant::H2),
        text("Body text", TextVariant::Body),
        text("Small print", TextVariant::Caption),
        Node::Divider,
        Node::Row(vec![
            Node::Button {
                id: "go".to_string(),
                label: "Go".to_string(),
                primary: true,
                action: Some(ResolvedAction {
                    name: "go".to_string(),
                    context: r#"{"n": 1}"#.parse().expect("json"),
                }),
            },
            Node::Button {
                id: "more".to_string(),
                label: "More".to_string(),
                primary: false,
                action: Some(ResolvedAction {
                    name: "more".to_string(),
                    context: "{}".parse().expect("json"),
                }),
            },
            Node::Button {
                id: "inert".to_string(),
                label: "Inert".to_string(),
                primary: false,
                action: None,
            },
        ]),
        Node::List(vec![
            Node::Card(Box::new(Node::CheckBox {
                id: "a#0".to_string(),
                label: "Bound box".to_string(),
                checked: false,
                path: Some("/a/0".to_string()),
            })),
            Node::CheckBox {
                id: "loose".to_string(),
                label: "Loose box".to_string(),
                checked: true,
                path: None,
            },
        ]),
        Node::TextField {
            id: "name".to_string(),
            label: "Name".to_string(),
            value: "sam".to_string(),
            path: Some("/name".to_string()),
        },
        Node::TextField {
            id: "fixed".to_string(),
            label: "Fixed".to_string(),
            value: "set".to_string(),
            path: None,
        },
    ])
}

#[test]
fn every_kind_of_node_draws() {
    let harness = harness(every_kind());
    for label in [
        "Title",
        "Section",
        "Body text",
        "Small print",
        "Go",
        "More",
        "Inert",
        "Bound box",
        "Loose box",
    ] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "Name")
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "Fixed")
            .is_some()
    );
}

#[test]
fn buttons_with_an_action_send_it_and_inert_ones_do_nothing() {
    let mut harness = harness(every_kind());
    harness.get_by_label("Go").click();
    harness.run();
    harness.get_by_label("More").click();
    harness.run();
    harness.get_by_label("Inert").click();
    harness.run();
    assert_eq!(
        harness.state().outbox,
        [
            Command::ViewAction {
                view: "v".to_string(),
                action: "go".to_string(),
                context: r#"{"n": 1}"#.parse().expect("json"),
            },
            Command::ViewAction {
                view: "v".to_string(),
                action: "more".to_string(),
                context: "{}".parse().expect("json"),
            },
        ]
    );
    assert_eq!(harness.state().feedback.cues(), [Cue::Click, Cue::Click]);
}

#[test]
fn bound_controls_queue_edits_and_unbound_ones_are_read_only() {
    let mut harness = harness(every_kind());
    harness.get_by_label("Bound box").click();
    harness.run();
    harness.get_by_label("Loose box").click();
    harness.run();
    // An unbound field cannot take focus, so typing goes nowhere.
    let fixed = harness.get_by_role_and_label(Role::TextInput, "Fixed");
    fixed.focus();
    fixed.type_text("!");
    harness.run();
    assert_eq!(harness.state().edits.len(), 1);
    let name = harness.get_by_role_and_label(Role::TextInput, "Name");
    name.focus();
    name.type_text("!");
    harness.run();
    let edits = &harness.state().edits;
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert_eq!(
        edits[0],
        ViewEdit {
            view: "v".to_string(),
            path: "/a/0".to_string(),
            value: EditValue::Bool(true),
        }
    );
    assert_eq!(edits[1].path, "/name");
    assert!(format!("{:?}", edits[1].value).starts_with("Text(\""));
}

#[test]
fn text_sizes_follow_their_variant() {
    assert_eq!(text_style("a", TextVariant::Body).text(), "a");
    assert_eq!(text_style("a", TextVariant::H1).text(), "a");
}
