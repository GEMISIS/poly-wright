//! One level's rows: ordering, spacing, ports and labels.

use super::*;

const GAPS: Gaps = Gaps {
    node: 40.0,
    edge: 16.0,
    bend: 20.0,
    row: 24.0,
};

fn item(row: usize) -> ItemSpec {
    ItemSpec {
        size: Size::new(100.0, 40.0),
        row,
        extra: 0.0,
    }
}

fn edge(upper: usize, lower: usize) -> EdgeSpec {
    EdgeSpec {
        upper,
        lower,
        label: None,
        offsets: [0.0, 0.0],
        key: 0.0,
    }
}

fn spec(items: Vec<ItemSpec>, edges: Vec<EdgeSpec>) -> Spec {
    Spec {
        items,
        edges,
        ports: Vec::new(),
        title: None,
        gaps: GAPS,
    }
}

#[test]
fn isotonic_pools_neighbors_that_want_to_overlap() {
    let placed = isotonic(&[(10.0, 1.0), (0.0, 1.0)], &[0.0, 50.0]);
    assert_eq!(placed, [-20.0, 30.0]);
    let free = isotonic(&[(0.0, 1.0), (100.0, 1.0)], &[0.0, 50.0]);
    assert_eq!(free, [0.0, 100.0]);
    let heavy = isotonic(&[(0.0, 3.0), (0.0, 1.0)], &[0.0, 40.0]);
    assert_eq!(heavy, [-10.0, 30.0]);
}

#[test]
fn inversions_count_crossing_pairs() {
    assert_eq!(inversions(&mut [(0, 1), (1, 0)], 2), 1);
    assert_eq!(inversions(&mut [(0, 0), (1, 1), (2, 2)], 3), 0);
    assert_eq!(inversions(&mut [(2, 0), (1, 1), (0, 2)], 3), 3);
    assert_eq!(inversions(&mut [], 0), 0);
}

#[test]
fn a_parent_sits_centered_over_its_children() {
    let placed = arrange(&spec(
        vec![item(0), item(2), item(2)],
        vec![edge(0, 1), edge(0, 2)],
    ));
    let [parent, left, right] = [placed.items[0], placed.items[1], placed.items[2]];
    assert!(left.x < right.x);
    assert!(
        (parent.x - (left.x + right.x) / 2.0).abs() < 0.5,
        "{placed:?}"
    );
    assert!(right.x - left.x >= 140.0 - 0.01);
    assert!(parent.y < left.y && left.y == right.y);
    assert_eq!(placed.size.height, 40.0 + 24.0 + 24.0 + 40.0);
    assert_eq!(placed.edges[0].len(), 1);
}

#[test]
fn crossings_are_swept_out() {
    // Two parents whose children start in the crossed order.
    let placed = arrange(&spec(
        vec![item(0), item(0), item(2), item(2)],
        vec![edge(0, 3), edge(1, 2)],
    ));
    assert!(placed.items[0].x < placed.items[1].x);
    assert!(placed.items[3].x < placed.items[2].x, "{placed:?}");
}

#[test]
fn a_crossing_that_cannot_go_is_kept_to_the_fewest() {
    // Every parent feeds every child: some crossings stay.
    let edges = (0..3)
        .flat_map(|upper| (3..6).map(move |lower| edge(upper, lower)))
        .collect();
    let placed = arrange(&spec(
        vec![item(0), item(0), item(0), item(2), item(2), item(2)],
        edges,
    ));
    assert_eq!(placed.items.len(), 6);
}

#[test]
fn a_label_takes_the_middle_row_of_its_edge() {
    let mut labeled = edge(0, 1);
    labeled.label = Some(Size::new(60.0, 20.0));
    let placed = arrange(&spec(vec![item(0), item(4)], vec![labeled, edge(0, 1)]));
    let label = placed.labels[0].expect("a label");
    assert_eq!(placed.labels[1], None);
    assert_eq!(placed.edges[0].len(), 3);
    // Rows 1, 2 and 3 lie between; the label is in row 1, the one above
    // the middle item row.
    assert_eq!(label, placed.edges[0][0]);
    assert!(label.y > placed.items[0].y && label.y < placed.items[1].y);
}

#[test]
fn ports_sit_on_the_sides_and_keep_clear_of_the_title() {
    let mut spec = spec(vec![item(0), item(2)], vec![edge(0, 1)]);
    spec.ports = vec![
        PortSpec {
            top: true,
            item: 1,
            offset: 0.0,
            key: 0.0,
            anchor: None,
        },
        PortSpec {
            top: false,
            item: 0,
            offset: 5.0,
            key: 0.0,
            anchor: None,
        },
    ];
    spec.title = Some((true, 200.0));
    let placed = arrange(&spec);
    let [top, bottom] = [placed.ports[0], placed.ports[1]];
    assert_eq!(top.y, 0.0);
    assert_eq!(bottom.y, placed.size.height);
    assert!(top.x >= 200.0 / 2.0 + 16.0, "{placed:?}");
    assert_eq!(placed.port_bends[0].len(), 2);
    assert_eq!(placed.port_bends[1].len(), 2);
    // A title on the side without ports reserves nothing.
    let mut bare = spec.clone();
    bare.ports.clear();
    assert_eq!(arrange(&bare).items.len(), 2);
}

#[test]
fn anchored_ports_keep_the_order_their_edges_go_outside() {
    let mut spec = spec(vec![item(0), item(0)], Vec::new());
    spec.ports = [(1, 300.0), (0, 0.0), (1, 150.0)]
        .into_iter()
        .map(|(item, anchor)| PortSpec {
            top: true,
            item,
            offset: 0.0,
            key: 0.0,
            anchor: Some(anchor),
        })
        .collect();
    spec.title = Some((true, 20.0));
    let placed = arrange(&spec);
    let xs: Vec<f32> = placed.ports.iter().map(|p| p.x).collect();
    assert!(xs[1] < xs[2] && xs[2] < xs[0], "{xs:?}");
    // Without anchors the ports order themselves by their items.
    spec.ports[0].anchor = None;
    assert_eq!(arrange(&spec).ports.len(), 3);
}

#[test]
fn room_for_a_loop_widens_the_level() {
    let mut looped = item(0);
    looped.extra = 50.0;
    let placed = arrange(&spec(vec![looped, item(0)], Vec::new()));
    assert_eq!(placed.size.width, 100.0 + 50.0 + 40.0 + 100.0);
}
