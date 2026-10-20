//! Whole diagrams, in every direction: nothing overlaps, frames hold their
//! nodes and only theirs, edges start and end on their nodes, the same
//! source always lays out the same, and a hundred nodes lay out fast.

use std::time::{Duration, Instant};

use super::*;
use crate::{Shape, parse};

/// Text measured the way a UI roughly would.
fn measure(item: Measure<'_>) -> Size {
    match item {
        Measure::Node(node) => {
            let lines = node.label.lines().count() as f32;
            let longest = node
                .label
                .lines()
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(0);
            let size = Size::new(
                (longest as f32 * 7.5 + 28.0).max(112.0),
                26.0 + lines * 18.0,
            );
            match node.shape {
                Shape::Diamond => Size::new(size.width * 1.5, size.height * 1.6),
                Shape::Circle => Size::new(size.width, size.width),
                _ => size,
            }
        }
        Measure::EdgeLabel(text) => Size::new(text.chars().count() as f32 * 6.5 + 14.0, 20.0),
        Measure::Title(text) => Size::new(text.chars().count() as f32 * 7.0, 14.0),
    }
}

fn laid(source: &str) -> (Flowchart, Layout) {
    let chart = parse(source).unwrap_or_else(|error| panic!("{error}"));
    let placed = layout(&chart, &measure);
    (chart, placed)
}

const ARCHITECTURE: &str = r#"flowchart TD
  subgraph clients [Clients]
    web["Web app<br/>react · vite"]
    mobile["Mobile app<br/>swift"]
  end
  subgraph edge [Edge]
    cdn["CDN"]
    gateway["API gateway<br/>rate limits"]
  end
  subgraph services [Services]
    api["API server"]
    auth("Auth")
    worker[["Job worker"]]
  end
  subgraph data [Data]
    db[("Postgres")]
    cache[("Redis")]
    files[("Object storage")]
  end
  web -->|static assets| cdn
  web -->|REST| gateway
  mobile -->|REST| gateway
  cdn --> files
  gateway --> api
  gateway -.-> auth
  api --> db
  api --> cache
  api -.->|enqueue| worker
  worker --> cache
  worker --> files
  worker --> db
"#;

const FLOW: &str = r#"flowchart TD
  start([Push]) --> build[Build] --> test{Tests pass?}
  test -->|yes| stage[Stage]
  test -->|no| fix[Fix]
  fix -.->|retry| start
  stage --> check{Healthy?}
  check -->|yes| prod[(Prod)]
  check -->|no| back[[Roll back]] --> fix
  prod --> prod
  prod -->|again| prod
  lone((Lone))
"#;

/// Nested subgraphs, edges leaving them up and down, a cycle through a
/// subgraph, a subgraph with nothing in it, and loops.
const NESTED: &str = r#"flowchart TD
  subgraph cloud [Cloud]
    subgraph k8s [Kubernetes]
      ingress --> svc[Service] --> pod1[Pod A] & pod2[Pod B]
      pod2 -->|retry| pod2
    end
    lb((LB)) --> ingress
    pod1 --> db[(DB)]
    subgraph empty [Nothing here]
    end
  end
  user([User]) -->|https| lb
  db -.->|backup| bucket[[Bucket]]
  bucket --> user
  pod1 --> user
  user <--> pod2
  subgraph side [Side]
    s1 --> s2
  end
  s2 --> svc
  svc --> s1
"#;

const SAMPLES: [&str; 3] = [ARCHITECTURE, FLOW, NESTED];

/// `source` with its header's direction swapped for `direction`.
fn turned(source: &str, direction: &str) -> String {
    let (_, rest) = source.split_once('\n').unwrap();
    format!("flowchart {direction}\n{rest}")
}

/// Whether `inner`'s subgraph is `outer` or inside it.
fn within(chart: &Flowchart, mut inner: Option<usize>, outer: usize) -> bool {
    while let Some(index) = inner {
        if index == outer {
            return true;
        }
        inner = chart.subgraphs[index].parent;
    }
    false
}

/// Everything that makes a layout readable.
fn check(name: &str, chart: &Flowchart, placed: &Layout) {
    let bounds = Rect {
        min: Point::new(-0.01, -0.01),
        max: Point::new(placed.size.width + 0.01, placed.size.height + 0.01),
    };
    for (i, a) in placed.nodes.iter().enumerate() {
        assert!(
            bounds.contains(a),
            "{name}: node {i} {a:?} outside {bounds:?}"
        );
        for (j, b) in placed.nodes.iter().enumerate().skip(i + 1) {
            assert!(!a.intersects(b), "{name}: nodes {i} and {j} overlap");
        }
        for (s, frame) in placed.subgraphs.iter().enumerate() {
            let Some(frame) = frame else { continue };
            if within(chart, chart.nodes[i].subgraph, s) {
                assert!(frame.rect.contains(a), "{name}: node {i} outside frame {s}");
            } else {
                assert!(
                    !frame.rect.intersects(a),
                    "{name}: node {i} inside frame {s}"
                );
            }
        }
    }
    for (s, frame) in placed.subgraphs.iter().enumerate() {
        let Some(frame) = frame else {
            continue;
        };
        assert!(frame.rect.contains(&frame.title), "{name}: title of {s}");
        for (t, other) in placed.subgraphs.iter().enumerate().skip(s + 1) {
            let Some(other) = other else { continue };
            let nested = chart.subgraphs[t]
                .parent
                .is_some_and(|p| within(chart, Some(p), s))
                || chart.subgraphs[s]
                    .parent
                    .is_some_and(|p| within(chart, Some(p), t));
            if !nested {
                assert!(
                    !frame.rect.intersects(&other.rect),
                    "{name}: frames {s} and {t}"
                );
            }
        }
    }
    for (e, (edge, route)) in chart.edges.iter().zip(&placed.edges).enumerate() {
        assert!(route.points.len() >= 2, "{name}: edge {e}");
        let near = |point: Point, node: usize| {
            let rect = placed.nodes[node];
            Rect {
                min: Point::new(rect.min.x - 0.5, rect.min.y - 0.5),
                max: Point::new(rect.max.x + 0.5, rect.max.y + 0.5),
            }
            .contains(&Rect {
                min: point,
                max: point,
            })
        };
        let last = route.points[route.points.len() - 1];
        assert!(
            near(route.points[0], edge.from),
            "{name}: edge {e} starts off its node"
        );
        assert!(near(last, edge.to), "{name}: edge {e} ends off its node");
        if let Some(label) = route.label {
            for (n, node) in placed.nodes.iter().enumerate() {
                assert!(
                    !label.intersects(node),
                    "{name}: edge {e}'s label on node {n}"
                );
            }
        }
    }
}

#[test]
fn every_sample_lays_out_cleanly_in_every_direction() {
    for (index, sample) in SAMPLES.iter().enumerate() {
        for direction in ["TD", "BT", "LR", "RL"] {
            let source = turned(sample, direction);
            let (chart, placed) = laid(&source);
            check(&format!("sample {index} {direction}"), &chart, &placed);
        }
    }
}

#[test]
fn edges_run_the_way_the_diagram_flows() {
    let center = |placed: &Layout, i: usize| placed.nodes[i].center();
    for (direction, check) in [
        (
            "TD",
            (|a: Point, b: Point| a.y < b.y) as fn(Point, Point) -> bool,
        ),
        ("BT", |a, b| a.y > b.y),
        ("LR", |a, b| a.x < b.x),
        ("RL", |a, b| a.x > b.x),
    ] {
        let (_, placed) = laid(&format!("flowchart {direction}\n  a --> b"));
        assert!(check(center(&placed, 0), center(&placed, 1)), "{direction}");
        let size = placed.size;
        if direction == "TD" || direction == "BT" {
            assert!(size.height > size.width / 2.0);
        } else {
            assert!(size.width > size.height);
        }
    }
}

#[test]
fn the_same_source_lays_out_the_same() {
    for sample in SAMPLES {
        assert_eq!(laid(sample).1, laid(sample).1);
    }
}

#[test]
fn an_empty_diagram_and_an_empty_subgraph_take_no_room() {
    let (_, placed) = laid("flowchart TD\n  subgraph s\n  end");
    assert_eq!(placed.size, Size::default());
    assert_eq!(placed.subgraphs, [None]);
    let (chart, placed) = laid(NESTED);
    let empty = chart
        .subgraphs
        .iter()
        .position(|s| s.id == "empty")
        .unwrap();
    assert_eq!(placed.subgraphs[empty], None);
}

#[test]
fn loops_and_labels_get_their_own_room() {
    let (chart, placed) = laid(FLOW);
    let prod = chart.node("prod").unwrap();
    let loops: Vec<&Route> = chart
        .edges
        .iter()
        .zip(&placed.edges)
        .filter(|(edge, _)| edge.from == prod && edge.to == prod)
        .map(|(_, route)| route)
        .collect();
    assert_eq!(loops.len(), 2);
    assert!(loops.iter().all(|route| route.points.len() == 4));
    assert!(loops[1].label.is_some() && loops[0].label.is_none());
    assert!(placed.nodes[prod].max.x < loops[1].label.unwrap().min.x);
}

#[test]
fn a_wide_title_widens_its_frame() {
    for direction in ["TD", "LR"] {
        let (_, placed) = laid(&format!(
            "flowchart {direction}\n  subgraph s [A title much wider than the one node in it]\n    a\n  end"
        ));
        let frame = placed.subgraphs[0].unwrap();
        assert!(frame.rect.contains(&frame.title), "{direction}");
        assert!(frame.rect.width() >= frame.title.width() + 2.0 * PAD - 0.01);
    }
}

#[test]
fn a_hundred_nodes_lay_out_quickly() {
    // Release builds take well under 5 ms; this bounds a debug build loosely.
    let mut source = String::from("flowchart TD\n");
    for group in 0..5 {
        source.push_str(&format!("  subgraph g{group}\n"));
        for i in 0..20 {
            source.push_str(&format!("    n{group}_{i}[\"Node {group}.{i}\"]\n"));
        }
        source.push_str("  end\n");
    }
    for group in 0..5 {
        for i in 0..20 {
            let next = (i + 1) % 20;
            source.push_str(&format!(
                "  n{group}_{i} --> n{group}_{}\n",
                (i * 7 + 3) % 20
            ));
            if i % 3 == 0 {
                source.push_str(&format!(
                    "  n{group}_{i} -->|x| n{}_{next}\n",
                    (group + 1) % 5
                ));
            }
        }
    }
    let chart = parse(&source).unwrap();
    assert_eq!(chart.nodes.len(), 100);
    let started = Instant::now();
    let placed = layout(&chart, &measure);
    let took = started.elapsed();
    check("hundred", &chart, &placed);
    assert!(took < Duration::from_secs(2), "{took:?}");
}
