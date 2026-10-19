//! One level laid out in rows: its items, the bends of its edges and its
//! ports, all in the level's own axes, where rows run down the page.
//!
//! Every edge crosses each row between its ends through a slot of its own
//! (a bend, or its label), so nothing it passes overlaps it. Rows are
//! ordered by barycenter sweeps that keep the ordering with the fewest
//! crossings, then placed by sweeps that pull each slot toward its
//! neighbors in the next row, each row solved exactly under its spacing.

use crate::{Point, Size};

/// How far apart things sit within a level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Gaps {
    /// Between two items in a row.
    pub(super) node: f32,
    /// Between an edge and anything else in a row.
    pub(super) edge: f32,
    /// Between two edges, or an edge and a label, side by side.
    pub(super) bend: f32,
    /// Between one row and the next.
    pub(super) row: f32,
}

/// An item to place: a node or a subgraph's block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ItemSpec {
    /// Its size.
    pub(super) size: Size,
    /// Its row, even.
    pub(super) row: usize,
    /// Room to keep free on its right, for a loop back to itself.
    pub(super) extra: f32,
}

/// An edge between two items, from the upper to the lower.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct EdgeSpec {
    /// The item above.
    pub(super) upper: usize,
    /// The item below.
    pub(super) lower: usize,
    /// Its label's size, if it has one.
    pub(super) label: Option<Size>,
    /// Where it meets each end, across from the end's center.
    pub(super) offsets: [f32; 2],
    /// Its order among edges that tie for a place in a row.
    pub(super) key: f32,
}

/// A port: where an edge leaves the level through its top or bottom side,
/// joined to one of its items.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PortSpec {
    /// On the top side, or else the bottom.
    pub(super) top: bool,
    /// The item it joins.
    pub(super) item: usize,
    /// Where it meets the item, across from the item's center.
    pub(super) offset: f32,
    /// Its edge's order among edges that tie for a place in a row.
    pub(super) key: f32,
    /// Where the edge goes outside, across the level, as an earlier pass
    /// found it. Ports with one keep its order.
    pub(super) anchor: Option<f32>,
}

/// A level to lay out.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Spec {
    /// Its items.
    pub(super) items: Vec<ItemSpec>,
    /// Its edges.
    pub(super) edges: Vec<EdgeSpec>,
    /// Its ports.
    pub(super) ports: Vec<PortSpec>,
    /// A title to keep ports away from: on the top side or else the
    /// bottom, and how wide.
    pub(super) title: Option<(bool, f32)>,
    /// Its spacing.
    pub(super) gaps: Gaps,
}

/// Where a level's pieces went, from its top left.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Placed {
    /// Each item's center.
    pub(super) items: Vec<Point>,
    /// Each edge's bends, top to bottom.
    pub(super) edges: Vec<Vec<Point>>,
    /// Each edge's label center, if it has a label.
    pub(super) labels: Vec<Option<Point>>,
    /// Each port, on the level's top or bottom side.
    pub(super) ports: Vec<Point>,
    /// Each port's edge's bends, top to bottom.
    pub(super) port_bends: Vec<Vec<Point>>,
    /// The level's size.
    pub(super) size: Size,
}

/// What a slot in a row holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Item,
    Bend,
    Label,
    Port,
    Title,
}

/// One place in a row.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    layer: usize,
    size: Size,
    kind: Kind,
    extra: f32,
    /// Its order among slots that tie for a place in their row.
    key: f32,
}

/// The part of an edge between two neighboring rows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    upper: usize,
    lower: usize,
    /// Where it meets each end, across from the end's center.
    offsets: [f32; 2],
    /// How hard placement pulls its ends into line.
    weight: f32,
}

/// The rows, as placement sees them.
struct Graph {
    slots: Vec<Slot>,
    segments: Vec<Segment>,
    layers: Vec<Vec<usize>>,
    /// Each edge's slots, then each port's, top to bottom.
    chains: Vec<Vec<usize>>,
    /// Each slot's segments to the row above, then to the row below.
    ups: Vec<Vec<usize>>,
    downs: Vec<Vec<usize>>,
    /// Which layers keep their order: port rows whose ports all have
    /// anchors.
    pinned: Vec<bool>,
    /// Each pinned port's anchor, by slot.
    anchors: Vec<Option<f32>>,
    /// Each slot's index in its row, while ordering.
    position: Vec<usize>,
    /// The key the next slots added take: their edge's.
    key: f32,
    gaps: Gaps,
}

/// How many ordering sweeps to try.
const ORDER_SWEEPS: usize = 12;

/// How many down-and-up placement sweeps to run, then how many balancing
/// ones that look both ways.
const PLACE_SWEEPS: usize = 4;
const BALANCE_SWEEPS: usize = 2;

/// How lightly a slot holds its place when nothing in the next row pulls
/// it.
const INERTIA: f32 = 0.05;

/// How hard a port is pulled toward where its edge goes outside.
const ANCHOR: f32 = 2.0;

/// Lay out `spec`.
pub(super) fn arrange(spec: &Spec) -> Placed {
    let mut graph = build(spec);
    order(&mut graph);
    let x = place(&graph);
    let (y, height) = rows(&graph);
    let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
    for (slot, &x) in graph.slots.iter().zip(&x) {
        left = left.min(x - slot.size.width / 2.0);
        right = right.max(x + slot.size.width / 2.0 + slot.extra);
    }
    let at = |slot: usize| Point::new(x[slot] - left, y[graph.slots[slot].layer]);
    let bends = |chain: &Vec<usize>| -> Vec<Point> {
        chain[1..chain.len() - 1].iter().map(|&s| at(s)).collect()
    };
    let (edges, ports) = graph.chains.split_at(spec.edges.len());
    Placed {
        items: (0..spec.items.len()).map(at).collect(),
        edges: edges.iter().map(bends).collect(),
        labels: edges
            .iter()
            .map(|chain| {
                chain
                    .iter()
                    .find(|&&s| graph.slots[s].kind == Kind::Label)
                    .map(|&s| at(s))
            })
            .collect(),
        ports: ports
            .iter()
            .zip(&spec.ports)
            .map(|(chain, port)| {
                at(if port.top {
                    chain[0]
                } else {
                    chain[chain.len() - 1]
                })
            })
            .collect(),
        port_bends: ports.iter().map(bends).collect(),
        size: Size::new(right - left, height),
    }
}

/// The slots and segments of `spec`'s rows: layer 0 holds the top ports,
/// then one layer per row, then the bottom ports.
fn build(spec: &Spec) -> Graph {
    let deepest = spec.items.iter().map(|item| item.row).max().unwrap_or(0);
    let last = deepest + 2;
    let mut graph = Graph {
        slots: spec
            .items
            .iter()
            .map(|item| Slot {
                layer: item.row + 1,
                size: item.size,
                kind: Kind::Item,
                extra: item.extra,
                key: 0.0,
            })
            .collect(),
        segments: Vec::new(),
        layers: vec![Vec::new(); last + 1],
        chains: Vec::new(),
        ups: Vec::new(),
        downs: Vec::new(),
        pinned: Vec::new(),
        anchors: Vec::new(),
        position: Vec::new(),
        key: 0.0,
        gaps: spec.gaps,
    };
    for edge in &spec.edges {
        let (from, to) = (
            spec.items[edge.upper].row + 1,
            spec.items[edge.lower].row + 1,
        );
        // The label sits in the middle row between the ends, or the row
        // above the middle when the middle is an item's row.
        let middle = (from + to) / 2;
        let label_layer = middle - usize::from((middle - from) % 2 == 0);
        graph.key = edge.key;
        let mut chain = vec![edge.upper];
        for layer in from + 1..to {
            let label = edge.label.filter(|_| layer == label_layer);
            chain.push(graph.add(
                layer,
                label.unwrap_or_default(),
                label.map_or(Kind::Bend, |_| Kind::Label),
            ));
        }
        chain.push(edge.lower);
        graph.link(&chain, edge.offsets);
    }
    // Ports' chains follow the edges' in `chains`.
    for port in &spec.ports {
        graph.key = port.key;
        let layer = spec.items[port.item].row + 1;
        let (chain, offsets) = if port.top {
            let mut chain = vec![graph.add(0, Size::default(), Kind::Port)];
            for at in 1..layer {
                chain.push(graph.add(at, Size::default(), Kind::Bend));
            }
            chain.push(port.item);
            (chain, [0.0, port.offset])
        } else {
            let mut chain = vec![port.item];
            for at in layer + 1..last {
                chain.push(graph.add(at, Size::default(), Kind::Bend));
            }
            chain.push(graph.add(last, Size::default(), Kind::Port));
            (chain, [port.offset, 0.0])
        };
        graph.link(&chain, offsets);
    }
    if let Some((top, width)) = spec.title {
        let layer = if top { 0 } else { last };
        if spec.ports.iter().any(|port| port.top == top) {
            graph.add(layer, Size::new(width, 0.0), Kind::Title);
        }
    }
    for (slot, data) in graph.slots.iter().enumerate() {
        graph.layers[data.layer].push(slot);
    }
    // Ports whose outside ends are known keep the order of those ends, and
    // the rows inside follow them.
    let port_slots: Vec<usize> = graph.chains[spec.edges.len()..]
        .iter()
        .zip(&spec.ports)
        .map(|(chain, port)| {
            if port.top {
                chain[0]
            } else {
                chain[chain.len() - 1]
            }
        })
        .collect();
    graph.pinned = vec![false; last + 1];
    graph.anchors = vec![None; graph.slots.len()];
    for (layer, top) in [(0, true), (last, false)] {
        let anchors: Option<Vec<(f32, usize)>> = spec
            .ports
            .iter()
            .zip(&port_slots)
            .filter(|(port, _)| port.top == top)
            .map(|(port, &slot)| port.anchor.map(|anchor| (anchor, slot)))
            .collect();
        let Some(mut sorted) = anchors.filter(|anchors| !anchors.is_empty()) else {
            continue;
        };
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let titles = graph.layers[layer]
            .iter()
            .copied()
            .filter(|&slot| graph.slots[slot].kind == Kind::Title);
        for &(anchor, slot) in &sorted {
            graph.anchors[slot] = Some(anchor);
        }
        graph.layers[layer] = titles
            .chain(sorted.into_iter().map(|(_, slot)| slot))
            .collect();
        graph.pinned[layer] = true;
    }
    graph.ups = vec![Vec::new(); graph.slots.len()];
    graph.downs = vec![Vec::new(); graph.slots.len()];
    for (i, segment) in graph.segments.iter().enumerate() {
        graph.downs[segment.upper].push(i);
        graph.ups[segment.lower].push(i);
    }
    graph
}

impl Graph {
    /// A new slot.
    fn add(&mut self, layer: usize, size: Size, kind: Kind) -> usize {
        self.slots.push(Slot {
            layer,
            size,
            kind,
            extra: 0.0,
            key: self.key,
        });
        self.slots.len() - 1
    }

    /// The segments along `chain`, meeting its ends at `offsets`.
    fn link(&mut self, chain: &[usize], offsets: [f32; 2]) {
        let last = chain.len() - 2;
        for (i, pair) in chain.windows(2).enumerate() {
            let bends = [pair[0], pair[1]]
                .iter()
                .filter(|&&s| self.slots[s].kind != Kind::Item)
                .count();
            self.segments.push(Segment {
                upper: pair[0],
                lower: pair[1],
                offsets: [
                    if i == 0 { offsets[0] } else { 0.0 },
                    if i == last { offsets[1] } else { 0.0 },
                ],
                weight: [1.0, 2.0, 8.0][bends],
            });
        }
        self.chains.push(chain.to_vec());
    }

    /// The least distance between the centers of neighbors `a` and `b`,
    /// `a` on the left.
    fn separation(&self, a: usize, b: usize) -> f32 {
        let (a, b) = (self.slots[a], self.slots[b]);
        let gap = match (a.kind, b.kind) {
            (Kind::Item, Kind::Item) => self.gaps.node,
            (Kind::Bend | Kind::Label, Kind::Bend | Kind::Label) => self.gaps.bend,
            _ => self.gaps.edge,
        };
        (a.size.width + b.size.width) / 2.0 + a.extra + gap
    }
}

/// Order every row to cross as few edges as the sweeps find.
fn order(graph: &mut Graph) {
    index(graph);
    let mut best = graph.layers.clone();
    let mut fewest = crossings(graph);
    for sweep in 0..ORDER_SWEEPS {
        if fewest == 0 {
            break;
        }
        let down = sweep % 2 == 0;
        let count = graph.layers.len();
        let layers: Vec<usize> = if down {
            (1..count).collect()
        } else {
            (0..count - 1).rev().collect()
        };
        for layer in layers {
            reorder(graph, layer, down);
        }
        let now = crossings(graph);
        if now < fewest {
            fewest = now;
            best = graph.layers.clone();
        }
    }
    graph.layers = best;
}

/// Note each slot's index in its row.
fn index(graph: &mut Graph) {
    graph.position = vec![0; graph.slots.len()];
    for layer in 0..graph.layers.len() {
        note(graph, layer);
    }
}

/// Note the index of each slot of `layer` in it.
fn note(graph: &mut Graph, layer: usize) {
    for (i, &slot) in graph.layers[layer].iter().enumerate() {
        graph.position[slot] = i;
    }
}

/// Sort `layer` by the mean position of each slot's neighbors in the row
/// above (`down`) or below, keeping a title first.
fn reorder(graph: &mut Graph, layer: usize, down: bool) {
    if graph.pinned[layer] {
        return;
    }
    let key = |slot: usize| {
        let (links, end): (&[usize], fn(&Segment) -> usize) = if down {
            (&graph.ups[slot], |s| s.upper)
        } else {
            (&graph.downs[slot], |s| s.lower)
        };
        if graph.slots[slot].kind == Kind::Title {
            return f32::NEG_INFINITY;
        }
        if links.is_empty() {
            return graph.position[slot] as f32;
        }
        let sum: usize = links
            .iter()
            .map(|&i| graph.position[end(&graph.segments[i])])
            .sum();
        sum as f32 / links.len() as f32
    };
    let mut keyed: Vec<(f32, usize)> = graph.layers[layer].iter().map(|&s| (key(s), s)).collect();
    let slots = &graph.slots;
    keyed.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(slots[a.1].key.total_cmp(&slots[b.1].key))
    });
    graph.layers[layer] = keyed.into_iter().map(|(_, slot)| slot).collect();
    note(graph, layer);
}

/// How many pairs of segments cross.
fn crossings(graph: &Graph) -> usize {
    let mut by_layer: Vec<Vec<(usize, usize)>> = vec![Vec::new(); graph.layers.len()];
    for segment in &graph.segments {
        by_layer[graph.slots[segment.upper].layer]
            .push((graph.position[segment.upper], graph.position[segment.lower]));
    }
    by_layer
        .iter_mut()
        .zip(graph.layers.iter().skip(1))
        .map(|(pairs, below)| inversions(pairs, below.len()))
        .sum()
}

/// How many pairs in `pairs`, sorted by their first position, are out of
/// order by their second, which is below `width`. A Fenwick tree counts
/// them in `n log n`.
fn inversions(pairs: &mut [(usize, usize)], width: usize) -> usize {
    pairs.sort_unstable();
    let mut tree = vec![0_usize; width + 1];
    let mut count = 0;
    for (seen, &(_, lower)) in pairs.iter().enumerate() {
        let mut at = lower + 1;
        let mut not_after = 0;
        while at > 0 {
            not_after += tree[at];
            at &= at - 1;
        }
        count += seen - not_after;
        let mut at = lower + 1;
        while at <= width {
            tree[at] += 1;
            at += at & at.wrapping_neg();
        }
    }
    count
}

/// Each slot's center across the rows.
fn place(graph: &Graph) -> Vec<f32> {
    let mut x = vec![0.0; graph.slots.len()];
    for layer in &graph.layers {
        let mut at = 0.0;
        for (i, &slot) in layer.iter().enumerate() {
            if i > 0 {
                at += graph.separation(layer[i - 1], slot);
            }
            x[slot] = at;
        }
        for &slot in layer {
            x[slot] -= at / 2.0;
        }
    }
    let count = graph.layers.len();
    let down: Vec<usize> = (0..count).collect();
    let up: Vec<usize> = (0..count).rev().collect();
    for _ in 0..PLACE_SWEEPS {
        for &layer in &down {
            settle(graph, &mut x, layer, (true, false));
        }
        for &layer in &up {
            settle(graph, &mut x, layer, (false, true));
        }
    }
    for _ in 0..BALANCE_SWEEPS {
        for &layer in down.iter().chain(&up) {
            settle(graph, &mut x, layer, (true, true));
        }
    }
    x
}

/// Move the slots of `layer` toward their neighbors above, below or both
/// (`look`), as close as its spacing allows.
fn settle(graph: &Graph, x: &mut [f32], layer: usize, look: (bool, bool)) {
    let slots = &graph.layers[layer];
    // Anchors are spread as the outside ends are, around wherever the
    // ports are now.
    let anchored: Vec<(f32, f32)> = slots
        .iter()
        .filter_map(|&slot| graph.anchors[slot].map(|anchor| (anchor, x[slot])))
        .collect();
    let count = anchored.len().max(1) as f32;
    let shift = anchored.iter().map(|(anchor, x)| x - anchor).sum::<f32>() / count;
    let targets: Vec<(f32, f32)> = slots
        .iter()
        .map(|&slot| {
            let mut weight = 0.0;
            let mut sum = 0.0;
            if let Some(anchor) = graph.anchors[slot] {
                weight += ANCHOR;
                sum += ANCHOR * (anchor + shift);
            }
            let mut pull = |segment: &Segment, other: usize, mine: f32, theirs: f32| {
                weight += segment.weight;
                sum += segment.weight * (x[other] + theirs - mine);
            };
            if look.0 {
                for &i in &graph.ups[slot] {
                    let s = &graph.segments[i];
                    pull(s, s.upper, s.offsets[1], s.offsets[0]);
                }
            }
            if look.1 {
                for &i in &graph.downs[slot] {
                    let s = &graph.segments[i];
                    pull(s, s.lower, s.offsets[0], s.offsets[1]);
                }
            }
            if weight == 0.0 {
                (x[slot], INERTIA)
            } else {
                (sum / weight, weight)
            }
        })
        .collect();
    let mut offsets = vec![0.0; slots.len()];
    for i in 1..slots.len() {
        offsets[i] = offsets[i - 1] + graph.separation(slots[i - 1], slots[i]);
    }
    for (slot, x_new) in slots.iter().zip(isotonic(&targets, &offsets)) {
        x[*slot] = x_new;
    }
}

/// The positions closest to `targets` (weighted least squares) that keep
/// each at least its `offsets` step from the one before: pool adjacent
/// violators on the positions less their offsets.
fn isotonic(targets: &[(f32, f32)], offsets: &[f32]) -> Vec<f32> {
    // Each block: total weight, weighted sum, length.
    let mut blocks: Vec<(f32, f32, usize)> = Vec::new();
    for (&(target, weight), offset) in targets.iter().zip(offsets) {
        blocks.push((weight, weight * (target - offset), 1));
        while let [.., (w0, s0, n0), (w1, s1, n1)] = blocks[..] {
            if s0 / w0 <= s1 / w1 {
                break;
            }
            blocks.truncate(blocks.len() - 2);
            blocks.push((w0 + w1, s0 + s1, n0 + n1));
        }
    }
    let mut placed = Vec::with_capacity(targets.len());
    for (weight, sum, len) in blocks {
        for _ in 0..len {
            placed.push(sum / weight + offsets[placed.len()]);
        }
    }
    placed
}

/// Each layer's center line, and the height from the first occupied
/// layer's top to the last one's bottom. A port row sits half a gap from
/// the row it joins: the frame's padding around it adds the rest.
fn rows(graph: &Graph) -> (Vec<f32>, f32) {
    let last = graph.layers.len() - 1;
    let heights: Vec<f32> = graph
        .layers
        .iter()
        .map(|layer| {
            layer
                .iter()
                .map(|&s| graph.slots[s].size.height)
                .fold(0.0, f32::max)
        })
        .collect();
    let occupied: Vec<usize> = (0..=last)
        .filter(|&l| !graph.layers[l].is_empty())
        .collect();
    let mut centers = vec![0.0; graph.layers.len()];
    let mut top = 0.0;
    for (i, &layer) in occupied.iter().enumerate() {
        if i > 0 {
            let ports = occupied[i - 1] == 0 || layer == last;
            top += if ports {
                graph.gaps.row / 2.0
            } else {
                graph.gaps.row
            };
        }
        centers[layer] = top + heights[layer] / 2.0;
        top += heights[layer];
    }
    (centers, top)
}

#[cfg(test)]
mod tests;
