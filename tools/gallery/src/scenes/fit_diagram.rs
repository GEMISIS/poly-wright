//! A diagram laid out for the width it has, its canvas as tall as the
//! chart (the panel scrolling as a whole to reach the rest): a wide
//! left-to-right chart in three titled groups with labelled edges, and a
//! tall top-down chart, each alone in a panel and beside a list. A short
//! left-to-right chart in a narrow pane, and a long chain beside a list,
//! are drawn top-down and whole. A launch too wide either way, beside a
//! list and alone, fades at the edges it runs past and offers "Show all":
//! shown at rest, used, dragged, and moved to its far end. A program's
//! modules given most of a panel beside a list opens cut in a small window,
//! and whole in its own row (#315). A tall chain and a wide chart in the
//! top pane of a split over tabs take the way that shows them largest in
//! their pane's share of the window (#359). Each is rendered at every size; the
//! gallery fails a scene that cuts something off unless it shows a cut on
//! purpose.

use eframe::egui::{self, accesskit::Role};
use egui_kittest::kittest::Queryable;
use panel_egui::views::flow;
use serde_json::json;

use super::{Scene, kit};
use crate::studio;

/// Three groups, left to right, with labels on the edges.
const WIDE: &str = "flowchart LR
  subgraph intake[Intake]
    form[Sign-up form] -->|submits| check[Check details]
    check -->|valid| account[Create account]
  end
  subgraph review[Review]
    queue[Review queue] -->|assigned| reviewer[Reviewer]
    reviewer -->|approved| approve[Approve]
    reviewer -->|needs work| back[Send back]
  end
  subgraph launch[Launch]
    welcome[Welcome email] -->|opens| tour[Product tour]
    tour -->|finished| active[Active member]
    tour -->|skipped| nudge[Reminder]
  end
  account -->|waits| queue
  approve -->|sends| welcome
  back -.->|fixes| form";

/// One chain, top to bottom, with a few branches.
const TALL: &str = "flowchart TD
  idea[Idea] --> draft[First draft]
  draft --> review{Good enough?}
  review -->|yes| design[Design pass]
  review -->|no| draft
  design --> build[Build it]
  build --> test[Run the checks]
  test --> fix{Anything broken?}
  fix -->|yes| build
  fix -->|no| docs[Write the guide]
  docs --> ship[Ship it]
  ship --> learn[Collect feedback]";

/// Seven steps, top to bottom: taller than the top pane of a split in a
/// laptop's window, and whole across it turned.
const CHAIN: &str = "flowchart TD
  plan[Plan] --> gather[Gather] --> sort[Sort] --> check[Check] --> build[Build]
  build --> review[Review] --> ship[Ship]";

/// Four stages, left to right, one sending work back: short and whole
/// across a wide pane, as its author laid it out.
const PIPELINE: &str = "flowchart LR
  draft[Draft] -->|ready| edit[Edit] -->|approved| publish[Publish] --> archive[Archive]
  edit -.->|changes| draft";

/// Five steps, left to right: too wide for a narrow pane, short enough
/// top-down.
const STEPS: &str = "flowchart LR
  draft[Draft] --> review[Review] --> approve[Approve] --> schedule[Schedule] --> publish[Publish]";

/// Fourteen steps, left to right: too long for a pane either way.
const LONG: &str = "flowchart LR
  a[Order placed] --> b[Payment] --> c[Fraud check] --> d[Pick] --> e[Pack]
  e --> f[Label] --> g[Hand to carrier] --> h[In transit] --> i[Out for delivery]
  i --> j[Delivered] --> k[Survey] --> l[Review] --> m[Reorder] --> n[Loyal customer]";

/// Too wide either way at every size: a kickoff that fans out to eight
/// teams (as wide laid out top-down), which meet again for a long run of
/// steps across.
const BOTH: &str = "flowchart LR
  k[Kickoff] --> t1[Design team]
  k[Kickoff] --> t2[Engineering]
  k[Kickoff] --> t3[Marketing team]
  k[Kickoff] --> t4[Sales team]
  k[Kickoff] --> t5[Support team]
  k[Kickoff] --> t6[Legal and policy]
  k[Kickoff] --> t7[Finance team]
  k[Kickoff] --> t8[Partner team]
  t1 --> r[Joint review]
  t2 --> r[Joint review]
  t3 --> r[Joint review]
  t4 --> r[Joint review]
  t5 --> r[Joint review]
  t6 --> r[Joint review]
  t7 --> r[Joint review]
  t8 --> r[Joint review]
  r --> p[Plan] --> b[Build] --> q[Quality check] --> s[Ship] --> m[Measure] --> l[Learn]";

/// A program's modules in five groups side by side, three layers deep:
/// too wide for most of a panel either way it is laid out, narrow enough
/// for all of it.
const ARCH: &str = "flowchart TD
  subgraph ui[Interface]
    shell[App shell] --> views[Panel views]
  end
  subgraph core[Core]
    model[Item model] --> store[Item store]
  end
  subgraph agents[Agents]
    planner[Planner] --> writer[Panel writer]
  end
  subgraph io[Files]
    files[Project files] --> watch[File watcher]
  end
  subgraph run[Commands]
    runner[Command runner] --> output[Live output]
  end
  views --> model
  writer --> store
  watch --> store
  output --> views";

/// An architecture panel: the diagram of the note `note` taking 62% of
/// the width beside a list of assets over a note's fields, as a panel
/// writer first laid out live run 9's.
fn arch_beside(note: &str) -> String {
    format!(
        "panel_id: arch\ntitle: \"Code Architecture\"\nlayout: {{ split: {{ direction: horizontal, ratio: 0.62, a: flow, b: {{ split: {{ direction: vertical, ratio: 0.5, a: list, b: fields }} }} }} }}\ncomponents:\n  - slot: flow\n    component: view.diagram\n    bind: {{ field: [note/{note}, /body] }}\n    controllers: [ctl.navigate]\n  - slot: list\n    component: view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: [title, type] }}\n  - slot: fields\n    component: view.field_grid\n    bind: {{ item: note/{note} }}\n    props: {{ fields: [title] }}\n"
    )
}

/// The same panel as its look sends it back for: the diagram in its own
/// full-width row, the list and the fields side by side under it.
fn arch_row(note: &str) -> String {
    arch_beside(note)
        .replace(
            "split: { direction: horizontal, ratio: 0.62, a: flow, b: { split: { direction: vertical, ratio: 0.5,",
            "split: { direction: vertical, ratio: 0.6, a: flow, b: { split: { direction: horizontal, ratio: 0.5,",
        )
}

/// A panel with the diagram of the note `note` in the top pane of a
/// vertical split at 0.6, as the panel guide lays one out, over tabs of a
/// list of assets and the note's fields (#359).
fn over_tabs(note: &str) -> String {
    format!(
        "panel_id: map\ntitle: \"Map\"\nlayout: {{ split: {{ direction: vertical, ratio: 0.6, a: flow, b: {{ tabs: [{{ title: Assets, content: list }}, {{ title: Details, content: fields }}] }} }} }}\ncomponents:\n  - slot: flow\n    component: view.diagram\n    bind: {{ field: [note/{note}, /body] }}\n    controllers: [ctl.navigate]\n  - slot: list\n    component: view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: [title, type] }}\n  - slot: fields\n    component: view.field_grid\n    bind: {{ item: note/{note} }}\n    props: {{ fields: [title] }}\n"
    )
}

/// [`over_tabs`] with a list of assets beside the diagram in the top pane:
/// a split inside a split, whose diagram divides the share of the window
/// its pane was given.
fn nested_over_tabs(note: &str) -> String {
    over_tabs(note).replace(
        "a: flow,",
        "a: { split: { direction: horizontal, ratio: 0.3, a: assets, b: flow } },",
    ) + "  - slot: assets\n    component: view.table\n    bind: { items: [brand_asset] }\n    props: { columns: [title] }\n"
}

/// A panel with a list taking most of its width beside the diagram of the
/// note `note`, in a narrow pane.
fn narrow(note: &str) -> String {
    beside_list(note).replace("ratio: 0.3", "ratio: 0.62")
}

/// A panel with the diagram of the note `note` alone.
fn alone(note: &str) -> String {
    kit::single(
        "flows",
        "Flows",
        "view.diagram",
        &format!("{{ field: [note/{note}, /body] }}"),
        "",
    )
}

/// A panel with a list of assets beside the diagram of the note `note`.
fn beside_list(note: &str) -> String {
    format!(
        "panel_id: flows\ntitle: \"Flows\"\nlayout: {{ split: {{ direction: horizontal, ratio: 0.3, a: list, b: flow }} }}\ncomponents:\n  - slot: list\n    component: view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: [title, type] }}\n  - slot: flow\n    component: view.diagram\n    bind: {{ field: [note/{note}, /body] }}\n    controllers: [ctl.navigate]\n"
    )
}

/// The studio's model with the two charts as notes.
fn model() -> crate::model::Model {
    let m = studio::model();
    m.create("note", "wide", json!({"title": "Sign-up", "body": WIDE}));
    m.create("note", "tall", json!({"title": "Release", "body": TALL}));
    m.create(
        "note",
        "steps",
        json!({"title": "Publishing", "body": STEPS}),
    );
    m.create("note", "long", json!({"title": "Orders", "body": LONG}));
    m.create("note", "both", json!({"title": "Launch", "body": BOTH}));
    m.create("note", "arch", json!({"title": "Modules", "body": ARCH}));
    m.create("note", "chain", json!({"title": "Steps", "body": CHAIN}));
    m.create(
        "note",
        "pipeline",
        json!({"title": "Pipeline", "body": PIPELINE}),
    );
    m
}

/// Drag the chart to the left `times` times, from where its "Design team"
/// node is first (a point on its canvas in view at every size).
fn drag_across(stage: &mut crate::stage::Stage, times: usize) {
    let from = stage
        .harness
        .get_by_role_and_label(Role::Button, "Design team")
        .rect()
        .center();
    for _ in 0..times {
        stage.drag(from, from + egui::vec2(-240.0, 0.0));
    }
}

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("fit-diagram-wide", |stage| {
            kit::open(stage, model(), &[&alone("wide")]);
        }),
        Scene::script("fit-diagram-tall", |stage| {
            kit::open(stage, model(), &[&alone("tall")]);
        }),
        // In a small window the list keeps its columns' width and the
        // chart's pane is too narrow for it: measured as cut, as its look
        // would send it back.
        Scene::script("fit-diagram-wide-list", |stage| {
            kit::open(stage, model(), &[&beside_list("wide")]);
        })
        .showing_cut(),
        Scene::script("fit-diagram-tall-list", |stage| {
            kit::open(stage, model(), &[&beside_list("tall")]);
        }),
        // Too wide either way, beside a list, moved by a drag: the part that
        // was out of view shows, and "Back to start" is offered.
        Scene::script("fit-diagram-moved", |stage| {
            kit::open(stage, model(), &[&beside_list("both")]);
            drag_across(stage, 1);
        }),
        // Too wide across for its narrow pane, it is drawn top-down there,
        // whole, the panel scrolling to the rest.
        Scene::script("fit-diagram-turned", |stage| {
            kit::open(stage, model(), &[&narrow("steps")]);
        }),
        // The common case: a long chain beside a list, drawn top-down and
        // whole, with nothing hidden and no controls.
        Scene::script("fit-diagram-long-list", |stage| {
            kit::open(stage, model(), &[&beside_list("long")]);
        }),
        // Too wide either way, beside a list: the right edge fades, and
        // "Show all" is offered from the first frame.
        Scene::script("fit-diagram-neither", |stage| {
            kit::open(stage, model(), &[&beside_list("both")]);
        }),
        // "Show all" used there: the whole chart, smaller, its top where it
        // was, and the way back.
        Scene::script("fit-diagram-show-all", |stage| {
            kit::open(stage, model(), &[&beside_list("both")]);
            stage.click(flow::SHOW_ALL);
        }),
        // Alone in a panel, in the flow of the page, and too wide either
        // way: it fades on the right and offers "Show all" in its band.
        Scene::script("fit-diagram-both-alone", |stage| {
            kit::open(stage, model(), &[&alone("both")]);
        }),
        // "Show all" used there.
        Scene::script("fit-diagram-both-alone-show-all", |stage| {
            kit::open(stage, model(), &[&alone("both")]);
            stage.click(flow::SHOW_ALL);
        }),
        // #315: a program's modules given 62% of the width beside a list
        // over fields opens with its right side hidden. The measure
        // reports it and the panel's look sends it back.
        Scene::script("fit-diagram-arch-beside", |stage| {
            kit::open(stage, model(), &[&arch_beside("arch")]);
        })
        .showing_cut(),
        // What the look asks for instead: the diagram in its own row, the
        // rest under it, the chart whole.
        Scene::script("fit-diagram-arch-row", |stage| {
            kit::open(stage, model(), &[&arch_row("arch")]);
        }),
        // #359: a tall chain in the top pane of a split over tabs. Laid out
        // the way that shows it largest in its pane's share of the window:
        // across where the window is wide, the tabs on the first screen.
        Scene::script("fit-diagram-tall-over-tabs", |stage| {
            kit::open(stage, model(), &[&over_tabs("chain")]);
        }),
        // A wide, short chart there: its author's way, whole, the tabs
        // under it.
        Scene::script("fit-diagram-wide-over-tabs", |stage| {
            kit::open(stage, model(), &[&over_tabs("pipeline")]);
        }),
        // A chart too big for its pane either way: whole and readable, its
        // pane as tall as it needs, the tabs following below.
        Scene::script("fit-diagram-big-over-tabs", |stage| {
            kit::open(stage, model(), &[&over_tabs("tall")]);
        }),
        // The short chart beside a list in the top pane: its way is chosen
        // from the share of the window that pane was given, never from the
        // height it needed last frame.
        Scene::script("fit-diagram-nested-over-tabs", |stage| {
            kit::open(stage, model(), &[&nested_over_tabs("pipeline")]);
        }),
        // Moved to its far end across: the left edge fades, and the controls
        // stay in their band, clear of the chart.
        Scene::script("fit-diagram-moved-end", |stage| {
            kit::open(stage, model(), &[&beside_list("both")]);
            drag_across(stage, 6);
        }),
    ]
}
