//! Drawing the content nodes, hand-built: documents, diagrams, tables,
//! charts, progress, badges, tabs and files a panel waits for, in both
//! themes, with their hover states.

use std::collections::BTreeMap;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use polywright_a2ui::{BadgeTone, ChartKind, NodeDetail, Series};

use super::chart::{compact, full, scale, summary};
use super::content::waiting_title;
use super::table::{NO_ROWS, is_numeric, share};
use super::*;
use crate::tests::themed_in;
use crate::views::messages;

/// What the tree under test reads and writes.
struct Bench {
    tree: Node,
    outbox: Vec<Command>,
    edits: Vec<ViewEdit>,
}

fn bench_ui(ui: &mut Ui, bench: &mut Bench) {
    let mut out = Out {
        outbox: &mut bench.outbox,
    };
    let mut ctx = TreeCtx::new("v", &mut bench.edits, &mut out);
    egui::ScrollArea::vertical().show(ui, |ui| node(ui, &bench.tree, &mut ctx));
}

/// A harness drawing `tree` in `theme`, whose tooltips show at once.
fn harness_in(theme: egui::Theme, tree: Node) -> Harness<'static, Bench> {
    let harness = themed_in(
        theme,
        bench_ui,
        Bench {
            tree,
            outbox: Vec::new(),
            edits: Vec::new(),
        },
    );
    harness
        .ctx
        .all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    harness
}

fn harness(tree: Node) -> Harness<'static, Bench> {
    harness_in(egui::Theme::Dark, tree)
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn series(name: &str, values: &[Option<f64>]) -> Series {
    Series {
        name: name.to_string(),
        values: values.to_vec(),
    }
}

const DOCUMENT: &str = "# How it fits\n\nThe *client* keeps a **local** store.\n\n## Parts\n\n\
    - `src/` holds the client\n\n> Conflicts resolve per field.\n\n---\n\n\
    ```mermaid\nflowchart LR\n  a --> b\n```\n\n```\nnpm test\n```\n\n\
    | Part | Owner |\n|---|---|\n| Client | Sam |\n\n### Notes\n\nDone.";

fn line_chart() -> Node {
    Node::Chart {
        id: "runs".to_string(),
        kind: ChartKind::Line,
        labels: strings(&["Mon", "Tue", "Wed", "Thu", "Fri"]),
        series: vec![
            series(
                "Passed",
                &[Some(1180.0), Some(1190.0), None, Some(1201.0), Some(1214.0)],
            ),
            series("Failed", &[Some(12.0), None, Some(14.0), None, Some(3.0)]),
        ],
    }
}

fn bar_chart() -> Node {
    Node::Chart {
        id: "areas".to_string(),
        kind: ChartKind::Bar,
        labels: strings(&["Client", "Store", "Sync"]),
        series: vec![
            series("Bugs", &[Some(4.0), Some(-2.0), None]),
            series("Tasks", &[Some(7.0), Some(0.0), Some(5.5)]),
        ],
    }
}

/// One of every content node.
fn content() -> Node {
    Node::Column(vec![
        Node::Markdown {
            id: "doc".to_string(),
            text: DOCUMENT.to_string(),
        },
        Node::Diagram {
            id: "flow".to_string(),
            source: "\n  graph TD\n  a --> b".to_string(),
            details: BTreeMap::from([("a".to_string(), NodeDetail::default())]),
        },
        Node::Table {
            id: "team".to_string(),
            columns: strings(&["Name", "Hours"]),
            rows: vec![strings(&["Ada", "12"]), strings(&["Grace", "1,204"])],
        },
        line_chart(),
        bar_chart(),
        Node::Chart {
            id: "lone".to_string(),
            kind: ChartKind::Line,
            labels: strings(&["a", "b", "c"]),
            series: vec![series("Visits", &[Some(1.0), None, Some(3.0)])],
        },
        Node::Progress {
            value: 0.62,
            label: Some("Share links".to_string()),
        },
        Node::Progress {
            value: 0.0,
            label: None,
        },
        Node::Row(
            [
                ("Calm", BadgeTone::Neutral),
                ("Fresh", BadgeTone::Accent),
                ("Green", BadgeTone::Success),
                ("Careful", BadgeTone::Warning),
                ("Broken", BadgeTone::Danger),
            ]
            .into_iter()
            .map(|(text, tone)| Node::Badge {
                text: text.to_string(),
                tone,
            })
            .collect(),
        ),
        Node::Waiting {
            id: "w1".to_string(),
            file: "docs/a.md".to_string(),
            problem: None,
        },
        Node::Waiting {
            id: "w2".to_string(),
            file: "data/r.json".to_string(),
            problem: Some("it isn’t valid JSON (eof)".to_string()),
        },
    ])
}

#[test]
fn every_content_node_draws_in_both_themes() {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let harness = harness_in(theme, content());
        for label in [
            "How it fits",
            "Parts",
            "Notes",
            "src/ holds the client",
            "Conflicts resolve per field.",
            "Calm",
            "Fresh",
            "Green",
            "Careful",
            "Broken",
            "Waiting for docs/a.md",
            "This fills in once the file is there.",
            "data/r.json can’t be shown",
            "It isn’t valid JSON (eof)",
        ] {
            assert!(
                harness.query_by_label(label).is_some(),
                "{theme:?}: {label}"
            );
        }
        // The document's mermaid block and the Diagram node, both drawn.
        let diagrams = harness
            .query_all_by_role_and_label(Role::Canvas, "Diagram, 2 nodes and 1 edge")
            .count();
        assert_eq!(diagrams, 2, "{theme:?}");
        for (role, label) in [
            (Role::Image, "Line chart of Passed, Failed"),
            (Role::Image, "Bar chart of Bugs, Tasks"),
            (Role::Image, "Line chart of Visits"),
            (Role::ColumnHeader, "Name"),
            (Role::ColumnHeader, "Part"),
            (Role::Cell, "Ada"),
            (Role::Cell, "1,204"),
            (Role::Cell, "Client"),
            (Role::ProgressIndicator, "Share links 62%"),
            (Role::ProgressIndicator, "0%"),
        ] {
            assert!(
                harness.query_by_role_and_label(role, label).is_some(),
                "{theme:?}: {role:?} {label}"
            );
        }
        assert!(
            harness.query_by_label("npm test").is_some(),
            "plain code stays code"
        );
    }
}

#[test]
fn tabs_switch_and_remember_the_choice() {
    let text = |text: &str| Node::Text {
        text: text.to_string(),
        variant: TextVariant::Body,
    };
    let mut harness = harness(Node::Tabs {
        id: "t".to_string(),
        tabs: vec![
            ("Overview".to_string(), text("First tab")),
            ("Details".to_string(), text("Second tab")),
        ],
    });
    assert!(harness.query_by_label("First tab").is_some());
    assert!(harness.query_by_label("Second tab").is_none());
    harness
        .get_by_role_and_label(Role::RadioButton, "Details")
        .click();
    harness.run();
    assert!(harness.query_by_label("Second tab").is_some());
    assert!(harness.query_by_label("First tab").is_none());
    harness.run();
    assert!(harness.query_by_label("Second tab").is_some(), "it stays");
    // Tabs built by hand with none draw nothing, and the remembered choice
    // never reaches past the last tab.
    harness.state_mut().tree = Node::Tabs {
        id: "t".to_string(),
        tabs: Vec::new(),
    };
    harness.run();
    assert!(harness.query_by_label("Second tab").is_none());
    assert!(is_empty(&harness.state().tree));
}

#[test]
fn chart_tooltips_show_the_hovered_label() {
    for chart in [line_chart(), bar_chart()] {
        let mut harness = harness(chart.clone());
        let Node::Chart {
            kind,
            series,
            labels,
            ..
        } = &chart
        else {
            unreachable!("a chart")
        };
        let rect = harness
            .get_by_role_and_label(Role::Image, &summary(*kind, series))
            .rect();
        // At the plot's right edge, then over a band in the middle.
        for x in [rect.right() - 4.0, rect.center().x] {
            harness.hover_at(egui::pos2(x, rect.center().y));
            harness.run();
            assert!(
                labels
                    .iter()
                    .any(|label| harness.query_by_label(label).is_some()),
                "{kind:?}: a tooltip names the label"
            );
        }
        // Off the plot, on the axis: no tooltip.
        harness.hover_at(egui::pos2(rect.left() + 2.0, rect.center().y));
        harness.run();
        assert!(
            labels
                .iter()
                .all(|label| harness.query_by_label(label).is_none())
        );
    }
}

#[test]
fn a_long_line_marks_only_the_hovered_point_and_empty_charts_draw() {
    let values: Vec<Option<f64>> = (0..30).map(|at| Some(f64::from(at % 7))).collect();
    let labels: Vec<String> = (0..30).map(|at| format!("Day {at}")).collect();
    let mut long = harness(Node::Chart {
        id: "long".to_string(),
        kind: ChartKind::Line,
        labels,
        series: vec![series("Runs", &values)],
    });
    let rect = long
        .get_by_role_and_label(Role::Image, "Line chart of Runs")
        .rect();
    long.hover_at(rect.center());
    long.run();
    assert!(long.query_by_label("Runs").is_some(), "the tooltip");
    let empty = harness(Node::Chart {
        id: "none".to_string(),
        kind: ChartKind::Bar,
        labels: Vec::new(),
        series: Vec::new(),
    });
    let rect = empty
        .get_by_role_and_label(Role::Image, "Bar chart of ")
        .rect();
    assert!(rect.width() > 0.0);
}

#[test]
fn table_cells_cut_to_fit_say_themselves_in_a_tooltip() {
    let long = "A very long task title that cannot possibly fit in a narrow column at all";
    let mut rows: Vec<Vec<String>> = (0..40)
        .map(|at| vec![format!("Task {at}"), format!("{at}%")])
        .collect();
    rows[0][0] = long.to_string();
    let mut harness = harness(Node::Table {
        id: "t".to_string(),
        columns: strings(&["Title", "Done"]),
        rows,
    });
    harness.set_size(egui::vec2(360.0, 600.0));
    harness.run();
    let cell = harness.get_by_role_and_label(Role::Cell, long).rect();
    harness.hover_at(cell.center());
    harness.run();
    assert!(
        harness.query_all_by_label(long).count() >= 2,
        "the cell and its tooltip"
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Cell, "Task 39")
            .is_none(),
        "rows past the scroll are not drawn"
    );
    let empty = harness_in(
        egui::Theme::Light,
        Node::Table {
            id: "e".to_string(),
            columns: strings(&["Title"]),
            rows: Vec::new(),
        },
    );
    assert!(empty.query_by_label(NO_ROWS).is_some());
}

#[test]
fn chat_markdown_shows_a_diagram_as_its_source() {
    let harness = themed_in(
        egui::Theme::Dark,
        |ui, text: &mut String| messages::markdown(ui, text),
        "> quoted\n\n```mermaid\ngraph TD\n```\n\n| A |\n|---|\n| 1 |\n\n***".to_string(),
    );
    assert!(harness.query_by_label("graph TD").is_some());
    assert!(harness.query_by_label("quoted").is_some());
    assert!(harness.query_by_role_and_label(Role::Cell, "1").is_some());
    assert!(harness.query_by_role(Role::Canvas).is_none());
}

#[test]
fn content_nodes_are_blocks_and_empty_when_they_show_nothing() {
    let markdown = |text: &str| Node::Markdown {
        id: "m".to_string(),
        text: text.to_string(),
    };
    assert!(is_empty(&markdown(" \n")));
    assert!(!is_empty(&markdown("# Hi")));
    assert!(is_empty(&Node::Diagram {
        id: "d".to_string(),
        source: String::new(),
        details: BTreeMap::new(),
    }));
    assert!(is_empty(&Node::Badge {
        text: " ".to_string(),
        tone: BadgeTone::Neutral,
    }));
    for shown in [
        line_chart(),
        Node::Table {
            id: "t".to_string(),
            columns: Vec::new(),
            rows: Vec::new(),
        },
        Node::Progress {
            value: 0.0,
            label: None,
        },
        Node::Waiting {
            id: "w".to_string(),
            file: "a".to_string(),
            problem: None,
        },
    ] {
        assert!(!is_empty(&shown), "{shown:?}");
        assert!(is_block(&shown), "{shown:?}");
    }
    assert!(is_block(&markdown("x")));
    let tabs = |text: &str| Node::Tabs {
        id: "t".to_string(),
        tabs: vec![("A".to_string(), markdown(text))],
    };
    assert!(is_empty(&tabs("")));
    assert!(!is_empty(&tabs("shown")));
    assert!(!is_block(&Node::Badge {
        text: "b".to_string(),
        tone: BadgeTone::Success,
    }));
}

#[test]
fn chart_scales_land_on_clean_ticks() {
    let only = |values: &[f64]| {
        scale(&[series(
            "s",
            &values.iter().copied().map(Some).collect::<Vec<_>>(),
        )])
    };
    assert_eq!(only(&[3.0, 7.0]), (0.0, 8.0, vec![0.0, 2.0, 4.0, 6.0, 8.0]));
    assert_eq!(only(&[]), (0.0, 1.0, vec![0.0, 0.25, 0.5, 0.75, 1.0]));
    assert_eq!(only(&[0.0]).1, 1.0);
    let (low, high, ticks) = only(&[-4.0, 9.0]);
    assert_eq!((low, high), (-5.0, 10.0));
    assert_eq!(ticks.first(), Some(&-5.0));
    assert_eq!(only(&[1180.0, 1214.0]).1, 1500.0);
    assert_eq!(only(&[37.0]).2.len(), 5);
}

#[test]
fn numbers_read_short_on_axes_and_in_full_in_tooltips() {
    for (value, short) in [
        (0.0, "0"),
        (0.25, "0.25"),
        (-0.001, "0"),
        (1500.0, "1.5K"),
        (20_000_000.0, "20M"),
        (3_200_000_000.0, "3.2B"),
        (-2500.0, "-2.5K"),
    ] {
        assert_eq!(compact(value), short, "{value}");
    }
    for (value, long) in [
        (1204.0, "1,204"),
        (1_234_567.891, "1,234,567.89"),
        (-98_765.5, "-98,765.5"),
        (12.0, "12"),
    ] {
        assert_eq!(full(value), long, "{value}");
    }
}

#[test]
fn columns_share_the_room() {
    assert_eq!(share(&[100.0, 100.0], 400.0), vec![200.0, 200.0]);
    assert_eq!(
        share(&[80.0, 400.0, 600.0], 600.0),
        vec![80.0, 208.0, 312.0]
    );
    assert_eq!(share(&[500.0, 500.0], 100.0), vec![64.0, 64.0]);
    let rows = vec![
        strings(&["1,204", "a"]),
        strings(&["40%", ""]),
        strings(&["-3.5", "7"]),
    ];
    assert!(is_numeric(&rows, 0));
    assert!(!is_numeric(&rows, 1));
    assert!(!is_numeric(&rows, 5), "a column with nothing in it");
}

#[test]
fn cards_side_by_side_line_up_without_growing() {
    let text = |t: &str| Node::Text {
        text: t.to_string(),
        variant: TextVariant::Body,
    };
    let tree = Node::Column(vec![
        Node::Row(vec![
            Node::Card(Box::new(Node::Column(vec![
                text("short"),
                Node::Progress {
                    value: 0.5,
                    label: Some("p".to_string()),
                },
            ]))),
            Node::Card(Box::new(Node::Column(vec![text("tall"), line_chart()]))),
            Node::Column(vec![text("loose")]),
        ]),
        text("after"),
    ]);
    let mut harness = harness(tree);
    let chart = harness
        .get_by_role_and_label(Role::Image, "Line chart of Passed, Failed")
        .rect();
    let after = harness.get_by_label("after").rect().top();
    // The tallest card's padding and the column's gap, and no more.
    assert_eq!(after, chart.bottom() + space::S16 + space::S12);
    for _ in 0..3 {
        harness.run();
        assert_eq!(harness.get_by_label("after").rect().top(), after);
    }
}

#[test]
fn a_waiting_card_says_what_it_waits_for() {
    assert_eq!(waiting_title("docs/a.md", None), "Waiting for docs/a.md");
    assert_eq!(
        waiting_title("x.json", Some("bad")),
        "x.json can’t be shown"
    );
    let harness = harness(Node::Waiting {
        id: "w".to_string(),
        file: "x.json".to_string(),
        problem: Some(String::new()),
    });
    assert!(harness.query_by_label("x.json can’t be shown").is_some());
}
