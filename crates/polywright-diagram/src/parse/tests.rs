//! The subset, statement by statement, and every error an agent can hit,
//! with where it points and what it says.

use super::*;
use crate::{Arrows, Stroke};

fn ok(source: &str) -> Flowchart {
    parse(source).unwrap_or_else(|error| panic!("{source:?}: {error}"))
}

fn err(source: &str) -> DiagramError {
    match parse(source) {
        Ok(chart) => panic!("{source:?} parsed: {chart:?}"),
        Err(error) => error,
    }
}

/// The error, checked to point at `line` and `column` and to say `says`.
fn fails(source: &str, line: usize, column: usize, says: &str) {
    let error = err(source);
    assert_eq!(
        (error.line, error.column),
        (line, column),
        "{source:?}: {error}"
    );
    assert!(error.message.contains(says), "{source:?}: {error}");
}

fn ids(chart: &Flowchart) -> Vec<&str> {
    chart.nodes.iter().map(|node| node.id.as_str()).collect()
}

fn pairs(chart: &Flowchart) -> Vec<(&str, &str)> {
    chart
        .edges
        .iter()
        .map(|edge| {
            (
                chart.nodes[edge.from].id.as_str(),
                chart.nodes[edge.to].id.as_str(),
            )
        })
        .collect()
}

#[test]
fn headers_set_the_direction() {
    for (header, direction) in [
        ("flowchart TD", Direction::TopDown),
        ("flowchart TB", Direction::TopDown),
        ("graph BT", Direction::BottomUp),
        ("graph LR", Direction::LeftRight),
        ("flowchart RL", Direction::RightLeft),
        ("flowchart", Direction::TopDown),
        ("  graph   LR  ", Direction::LeftRight),
        ("%% a comment first\n\nflowchart LR", Direction::LeftRight),
    ] {
        let chart = ok(header);
        assert_eq!(chart.direction, direction, "{header}");
        assert!(chart.nodes.is_empty() && chart.edges.is_empty());
    }
}

#[test]
fn a_header_can_carry_statements_after_a_semicolon() {
    let chart = ok("graph TD; A-->B; B-->C;\n");
    assert_eq!(ids(&chart), ["A", "B", "C"]);
    assert_eq!(pairs(&chart), [("A", "B"), ("B", "C")]);
}

#[test]
fn headers_that_are_not_flowcharts_say_what_is_supported() {
    fails(
        "sequenceDiagram\n  A->>B: hi",
        1,
        1,
        "Only flowcharts are supported",
    );
    fails("  pie", 1, 3, "found `pie`");
    fails(
        "flowchart XY",
        1,
        11,
        "Expected a direction: TD, TB, BT, LR or RL, found `XY`",
    );
    fails("flowchart -->", 1, 11, "found `-->`");
    fails(
        "flowchart TD extra",
        1,
        14,
        "Expected the end of the line after the header",
    );
    for empty in ["", "\n  \n", "%% nothing but a comment"] {
        fails(empty, 1, 1, "This diagram is empty");
    }
}

#[test]
fn nodes_take_every_shape_and_keep_their_labels() {
    let chart = ok("flowchart TD
  a
  b[Box]
  c(Rounded)
  d([Stadium])
  e((Circle))
  f{Decision}
  g[[Subroutine]]
  h[(Database)]
  i>Flag]
  j[  spaced  ]
  k[]");
    let shapes: Vec<(Shape, &str)> = chart
        .nodes
        .iter()
        .map(|node| (node.shape, node.label.as_str()))
        .collect();
    assert_eq!(
        shapes,
        [
            (Shape::Box, "a"),
            (Shape::Box, "Box"),
            (Shape::Rounded, "Rounded"),
            (Shape::Stadium, "Stadium"),
            (Shape::Circle, "Circle"),
            (Shape::Diamond, "Decision"),
            (Shape::Subroutine, "Subroutine"),
            (Shape::Cylinder, "Database"),
            (Shape::Flag, "Flag"),
            (Shape::Box, "spaced"),
            (Shape::Box, "k"),
        ]
    );
}

#[test]
fn labels_quote_break_and_decode() {
    let chart = ok(r#"flowchart LR
  q["Queue (SQS) [fifo] {x}"]
  api["API<br/>node · express<br>v2"]
  amp["A &amp; B &lt;3&gt; #quot;hi&quot; it&#39;s&nbsp;ok"]
  tags["<b>bold</b> <i>and</i> a < b > c & d # e"]
  odd["x <br /> y <BR/> z"]"#);
    let node = |id: &str| &chart.nodes[chart.node(id).unwrap()];
    assert_eq!(node("q").label, "Queue (SQS) [fifo] {x}");
    assert_eq!(node("api").label, "API\nnode · express\nv2");
    assert_eq!(node("api").title(), "API");
    assert_eq!(node("api").subtitle(), Some("node · express\nv2"));
    assert_eq!(node("q").subtitle(), None);
    assert_eq!(node("amp").label, "A & B <3> \"hi\" it's ok");
    assert_eq!(node("tags").label, "bold and a < b > c & d # e");
    assert_eq!(node("odd").label, "x\ny\nz");
}

#[test]
fn a_later_mention_can_relabel_and_reshape_a_node() {
    let chart = ok("flowchart TD\n  a --> b\n  a((Start)) --> c\n  a[\" \"]");
    assert_eq!(ids(&chart), ["a", "b", "c"]);
    assert_eq!(chart.nodes[0].shape, Shape::Box);
    assert_eq!(chart.nodes[0].label, "Start");
}

#[test]
fn ids_take_inner_dashes_but_not_arrows() {
    let chart = ok("flowchart TD\n  web-app-->api_v2\n  x-.->y\n  é --> ü");
    assert_eq!(ids(&chart), ["web-app", "api_v2", "x", "y", "é", "ü"]);
}

#[test]
fn edges_take_every_stroke_end_and_length() {
    let chart = ok("flowchart TD
  a --> b
  a --- b
  a -.-> b
  a -.- b
  a ==> b
  a === b
  a <--> b
  a <-.-> b
  a <==> b
  a ---> b
  a ----- b
  a -...-> b
  a ====> b
  a --------------> b");
    let edges: Vec<(Stroke, Arrows, usize)> = chart
        .edges
        .iter()
        .map(|edge| (edge.stroke, edge.arrows, edge.length))
        .collect();
    assert_eq!(
        edges,
        [
            (Stroke::Solid, Arrows::End, 1),
            (Stroke::Solid, Arrows::None, 1),
            (Stroke::Dotted, Arrows::End, 1),
            (Stroke::Dotted, Arrows::None, 1),
            (Stroke::Thick, Arrows::End, 1),
            (Stroke::Thick, Arrows::None, 1),
            (Stroke::Solid, Arrows::Both, 1),
            (Stroke::Dotted, Arrows::Both, 1),
            (Stroke::Thick, Arrows::Both, 1),
            (Stroke::Solid, Arrows::End, 2),
            (Stroke::Solid, Arrows::None, 3),
            (Stroke::Dotted, Arrows::End, 3),
            (Stroke::Thick, Arrows::End, 3),
            (Stroke::Solid, Arrows::End, 6),
        ]
    );
}

#[test]
fn edges_take_labels_both_ways() {
    let chart = ok(r#"flowchart LR
  a -->|REST| b
  a --> | spaced | b
  a -->| "quoted|pipe" | b
  a -- inline --> b
  a -- "quoted inline" --- b
  a -. dotted .-> b
  a -. dotted line .- b
  a == thick ==> b
  a == thick line === b
  a --oops--> b
  a -->|| b
  a -->|x<br/>y| b"#);
    let labels: Vec<Option<&str>> = chart.edges.iter().map(|e| e.label.as_deref()).collect();
    assert_eq!(
        labels,
        [
            Some("REST"),
            Some("spaced"),
            Some("quoted|pipe"),
            Some("inline"),
            Some("quoted inline"),
            Some("dotted"),
            Some("dotted line"),
            Some("thick"),
            Some("thick line"),
            Some("oops"),
            None,
            Some("x\ny"),
        ]
    );
}

#[test]
fn chains_and_groups_link_every_pair() {
    let chart = ok("flowchart TD\n  a --> b --> c\n  a & b --> c & d\n  e & f");
    assert_eq!(
        pairs(&chart),
        [
            ("a", "b"),
            ("b", "c"),
            ("a", "c"),
            ("a", "d"),
            ("b", "c"),
            ("b", "d"),
        ]
    );
    assert_eq!(ids(&chart), ["a", "b", "c", "d", "e", "f"]);
}

#[test]
fn edge_errors_point_at_the_arrow_and_list_the_supported_ones() {
    fails("flowchart TD\n  a -> b", 2, 5, "`-` isn't an edge");
    fails("flowchart TD\n  a => b", 2, 5, "`=` isn't an edge");
    fails(
        "flowchart TD\n  a -- b",
        2,
        5,
        "This edge label isn't closed",
    );
    fails("flowchart TD\n  a -- text -- b", 2, 5, "`--` isn't an edge");
    fails(
        "flowchart TD\n  a -. text b",
        2,
        5,
        "This edge label isn't closed",
    );
    fails(
        "flowchart TD\n  a --o b",
        2,
        5,
        "Circle and cross edge ends",
    );
    fails("flowchart TD\n  a ---x", 2, 5, "Circle and cross edge ends");
    fails("flowchart TD\n  a <-- b", 2, 5, "must end with `>`");
    fails("flowchart TD\n  a <--- b", 2, 5, "must end with `>`");
    fails(
        "flowchart TD\n  a -->|\"open| b",
        2,
        9,
        "This quote isn't closed",
    );
    fails(
        "flowchart TD\n  a -->|\"x\" y| b",
        2,
        8,
        "This edge label isn't closed",
    );
    fails("flowchart TD\n  a < b", 2, 5, "`<` starts an arrow");
    fails(
        "flowchart TD\n  a -->|oops b",
        2,
        8,
        "This edge label isn't closed",
    );
    fails(
        "flowchart TD\n  a -- one -->|two| b",
        2,
        15,
        "already has a label",
    );
    fails("flowchart TD\n  a --> ", 2, 9, "Expected a node id");
    fails("flowchart TD\n  a --> -->", 2, 9, "found `-->`");
    fails(
        "flowchart TD\n  a b",
        2,
        5,
        "Expected an arrow (-->, ---, -.->, -.-, ==> or ===)",
    );
    fails("flowchart TD\n  a & ", 2, 7, "Expected a node id");
}

#[test]
fn shape_errors_say_how_to_write_it() {
    fails(
        "flowchart TD\n  a{{hex}}",
        2,
        4,
        "The shape `a{{…` isn't supported",
    );
    fails(
        "flowchart TD\n  a[/lean/]",
        2,
        4,
        "isn't supported. Use one of A[text]",
    );
    fails("flowchart TD\n  a[\\lean\\]", 2, 4, "isn't supported");
    fails("flowchart TD\n  a(((x)))", 2, 4, "isn't supported");
    fails(
        "flowchart TD\n  a[Queue (SQS)]",
        2,
        11,
        "`(` in a label must be quoted: write `a[\"Queue (…\"]`",
    );
    fails(
        "flowchart TD\n  a[unclosed",
        2,
        13,
        "Expected `]` to close the label of `a` (opened at column 4)",
    );
    fails(
        "flowchart TD\n  a[\"quoted\" tail]",
        2,
        14,
        "Expected `]` to close the label",
    );
    fails(
        "flowchart TD\n  a[\"never closed]",
        2,
        5,
        "This quote isn't closed",
    );
    fails("flowchart TD\n  a [spaced]", 2, 5, "Expected an arrow");
}

#[test]
fn node_errors_name_the_problem() {
    fails(
        "flowchart TD\n  --> b",
        2,
        3,
        "Expected a node id (letters, digits, `_` or `-`) or a node, an edge",
    );
    fails("flowchart TD\n  end --> b", 2, 3, "`end` closes a subgraph");
    fails("flowchart TD\n  a --> end", 2, 9, "`end` closes a subgraph");
    fails(
        "flowchart TD\n  a::: --> b",
        2,
        7,
        "Expected a class name after `:::`",
    );
    fails(
        "flowchart TD\n  a --> b %% trailing",
        2,
        11,
        "A comment (`%%`) goes on its own line",
    );
}

#[test]
fn subgraphs_nest_and_take_titles_every_way() {
    let chart = ok(r#"flowchart TD
  subgraph outer [Outer title]
    direction LR
    subgraph inner["Inner<br/>title"]
      a
    end
    b
  end
  subgraph lonely
  end
  subgraph "Quoted title"
    c
  end
  subgraph Some words here
    d
  end
  subgraph plain [ unquoted title ]
  end"#);
    let subgraphs: Vec<(&str, &str, Option<usize>)> = chart
        .subgraphs
        .iter()
        .map(|s| (s.id.as_str(), s.title.as_str(), s.parent))
        .collect();
    assert_eq!(
        subgraphs,
        [
            ("outer", "Outer title", None),
            ("inner", "Inner title", Some(0)),
            ("lonely", "lonely", None),
            ("subgraph-4", "Quoted title", None),
            ("subgraph-5", "Some words here", None),
            ("plain", "unquoted title", None),
        ]
    );
    let homes: Vec<Option<usize>> = chart.nodes.iter().map(|n| n.subgraph).collect();
    assert_eq!(homes, [Some(1), Some(0), Some(3), Some(4)]);
}

#[test]
fn a_node_belongs_to_the_first_subgraph_that_closes_around_it() {
    let chart = ok("flowchart TD
  top --> a
  subgraph one
    a --> b
  end
  subgraph two
    b --> c
    subgraph three
      c
    end
  end");
    let homes: Vec<(&str, Option<usize>)> = chart
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.subgraph))
        .collect();
    assert_eq!(
        homes,
        [
            ("top", None),
            ("a", Some(0)),
            ("b", Some(0)),
            ("c", Some(2))
        ]
    );
}

#[test]
fn subgraph_errors_point_at_the_statement() {
    fails(
        "flowchart TD\n  subgraph",
        2,
        11,
        "`subgraph` needs an id or a title",
    );
    fails(
        "flowchart TD\n  subgraph -->",
        2,
        12,
        "`subgraph` needs an id or a title",
    );
    fails(
        "flowchart TD\n  subgraph a [Title\n  end",
        2,
        20,
        "Expected `]` to close the title of subgraph `a`",
    );
    fails(
        "flowchart TD\n  subgraph a\n  end\n  subgraph a\n  end",
        4,
        11,
        "Two subgraphs are called `a`",
    );
    fails(
        "flowchart TD\n  subgraph a\n    x",
        2,
        11,
        "Subgraph `a` has no `end`",
    );
    fails(
        "flowchart TD\n  end",
        2,
        3,
        "This `end` has no `subgraph` to close",
    );
    fails(
        "flowchart TD\n  subgraph api\n    a\n  end\n  b --> api",
        5,
        9,
        "`api` names both a subgraph and a node",
    );
    fails(
        "flowchart TD\n  direction XY",
        2,
        13,
        "Expected a direction",
    );
    fails(
        "flowchart TD\n  subgraph \"open",
        2,
        12,
        "This quote isn't closed",
    );
    fails(
        "flowchart TD\n  subgraph a [\"open]",
        2,
        15,
        "This quote isn't closed",
    );
}

#[test]
fn styles_tint_nodes_with_the_nearest_tone() {
    let chart = ok("flowchart TD
  classDef db fill:#fd6,stroke:#c60
  classDef quiet fill:#eee
  classDef a,b stroke:blue
  classDef default stroke:#0a0
  x[(DB)]:::db
  y:::quiet
  z
  w
  v
  u:::undefined
  class w,  v a
  style z fill:#f9f,stroke-width:4px
  style v stroke-width:2px
  style sub fill:red
  linkStyle 0,1 stroke:#f66
  linkStyle default stroke:#999
  subgraph sub
    t
  end
  class sub db");
    let tones: Vec<(&str, Option<Tone>)> = chart
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.tone))
        .collect();
    assert_eq!(
        tones,
        [
            ("x", Some(Tone::Orange)),
            ("y", None),
            ("z", Some(Tone::Purple)),
            ("w", Some(Tone::Blue)),
            ("v", Some(Tone::Blue)),
            ("u", Some(Tone::Green)),
            ("t", Some(Tone::Green)),
        ]
    );
}

#[test]
fn style_errors_say_what_they_need() {
    fails(
        "flowchart TD\n  classDef",
        2,
        11,
        "`classDef` needs a class name",
    );
    fails(
        "flowchart TD\n  classDef a, ",
        2,
        15,
        "`classDef` needs a class name",
    );
    fails(
        "flowchart TD\n  class a",
        2,
        10,
        "`class` needs nodes and a class name",
    );
    fails(
        "flowchart TD\n  class",
        2,
        8,
        "`class` needs nodes and a class name",
    );
    fails("flowchart TD\n  style", 2, 8, "`style` needs a node id");
    fails(
        "flowchart TD\n  style fill:#f00",
        2,
        9,
        "`fill` isn't a node in this diagram",
    );
    fails(
        "flowchart TD\n  style ghost fill:#f00",
        2,
        9,
        "`ghost` isn't a node in this diagram",
    );
    fails(
        "flowchart TD\n  a\n  class a,ghost x",
        3,
        9,
        "`ghost` isn't a node",
    );
    fails(
        "flowchart TD\n  linkStyle x stroke:red",
        2,
        13,
        "`linkStyle` takes edge numbers from 0",
    );
    fails(
        "flowchart TD\n  linkStyle 0, stroke:red",
        2,
        13,
        "`linkStyle` takes edge numbers",
    );
}

#[test]
fn clicks_link_nodes_to_files_and_urls() {
    let chart = ok(r#"flowchart TD
  a & b & c & d
  click a "src/a.ts" "The &lt;A&gt; module"
  click b href "https://example.com/b" "B" _blank
  click c "./docs/c.md"
  click d href "  spaced.md  "
  subgraph s
    e
  end
  click s "src/s""#);
    let links: Vec<Option<(&str, Option<&str>)>> = chart
        .nodes
        .iter()
        .map(|n| {
            n.link
                .as_ref()
                .map(|l| (l.target.as_str(), l.tooltip.as_deref()))
        })
        .collect();
    assert_eq!(
        links,
        [
            Some(("src/a.ts", Some("The <A> module"))),
            Some(("https://example.com/b", Some("B"))),
            Some(("./docs/c.md", None)),
            Some(("spaced.md", None)),
            None,
        ]
    );
}

#[test]
fn click_errors_say_only_links_are_supported() {
    fails(
        "flowchart TD\n  click",
        2,
        8,
        "`click` links a node to a file or URL in quotes",
    );
    fails(
        "flowchart TD\n  a\n  click a callback",
        3,
        11,
        "callbacks aren't supported",
    );
    fails(
        "flowchart TD\n  a\n  click a call go()",
        3,
        11,
        "callbacks aren't supported",
    );
    fails(
        "flowchart TD\n  click ghost \"x\"",
        2,
        9,
        "`ghost` isn't a node",
    );
    fails(
        "flowchart TD\n  a\n  click a \"x\" \"open",
        3,
        15,
        "This quote isn't closed",
    );
    fails(
        "flowchart TD\n  a\n  click a \"open",
        3,
        11,
        "This quote isn't closed",
    );
}

#[test]
fn limits_stop_diagrams_too_big_to_show() {
    let nodes: String = (0..=MAX_NODES).map(|i| format!("  n{i}\n")).collect();
    fails(
        &format!("flowchart TD\n{nodes}"),
        MAX_NODES + 2,
        3,
        "more than 300 nodes",
    );
    let edges: String = (0..=MAX_EDGES).map(|_| "  a --> b\n").collect();
    fails(
        &format!("flowchart TD\n{edges}"),
        MAX_EDGES + 2,
        5,
        "more than 600 edges",
    );
    let subgraphs: String = (0..=MAX_SUBGRAPHS)
        .map(|i| format!("  subgraph s{i}\n  end\n"))
        .collect();
    fails(
        &format!("flowchart TD\n{subgraphs}"),
        2 * MAX_SUBGRAPHS + 2,
        11,
        "more than 300 subgraphs",
    );
}

#[test]
fn windows_line_endings_and_keyword_lookalikes_read_as_nodes() {
    let chart = ok("flowchart TD\r\n  classes --> endpoint\r\n  styles;clicks\r\n");
    assert_eq!(ids(&chart), ["classes", "endpoint", "styles", "clicks"]);
}

#[test]
fn errors_print_their_place() {
    let error = err("flowchart TD\n  a -> b");
    assert_eq!(
        error.to_string(),
        format!("line 2, column 5: {}", error.message)
    );
}
