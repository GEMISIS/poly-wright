//! Where everything in a flowchart goes. Each subgraph is laid out on its
//! own, innermost first, and becomes a block in its parent; then every
//! edge is routed through the levels it crosses.
//!
//! Levels are laid out top down, in their own axes: a left-to-right
//! diagram is laid out as a top-down one with every size turned, and
//! turned back at the end, so one algorithm serves every direction.

mod arrange;
mod rank;
mod route;

use std::collections::BTreeMap;

use crate::{Direction, Flowchart, Frame, Layout, Measure, Point, Rect, Route, Size};
use arrange::{EdgeSpec, Gaps, ItemSpec, Placed, PortSpec, Spec};
use rank::Link;
use route::Ends;

/// Spacing in a top-down or bottom-up diagram.
const VERTICAL: Gaps = Gaps {
    node: 40.0,
    edge: 16.0,
    bend: 20.0,
    row: 24.0,
};

/// Spacing in a left-to-right or right-to-left diagram, in its turned axes.
const HORIZONTAL: Gaps = Gaps {
    node: 22.0,
    edge: 14.0,
    bend: 16.0,
    row: 34.0,
};

/// How many times the layout is redone with what the last pass found:
/// each subgraph's ports in the order their edges go outside, and edges
/// that tie in a row in the order of their nodes. The second time, the
/// two sides of a gap between subgraphs agree.
const REFINE: usize = 2;

/// A frame's padding around its content, below it and on its sides.
pub(crate) const PAD: f32 = 14.0;
/// The space above a frame's title.
pub(crate) const TITLE_TOP: f32 = 10.0;
/// The space between a frame's title and its content.
pub(crate) const TITLE_GAP: f32 = 6.0;

/// What a level holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    /// A node, by index.
    Node(usize),
    /// A subgraph's block, by the subgraph's index.
    Block(usize),
}

/// The whole diagram, or the inside of one subgraph.
#[derive(Debug, Default)]
struct Level {
    /// The subgraph, or `None` for the whole diagram.
    subgraph: Option<usize>,
    /// How deep it is: the whole diagram is 0.
    depth: usize,
    /// Its nodes, and the blocks of the subgraphs right inside it.
    items: Vec<Item>,
    /// The edges whose ends are in two of its items: the edge, and the
    /// items holding its start and its end.
    links: Vec<(usize, usize, usize)>,
    /// The edges that leave through its frame: the edge, whether through
    /// the top, and the item inside that it joins.
    ports: Vec<(usize, bool, usize)>,
}

/// How one edge crosses the levels.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Path {
    /// The level where its ends meet.
    level: usize,
    /// Its index among that level's links.
    link: usize,
    /// The subgraphs it leaves from its start, innermost first.
    from: Vec<usize>,
    /// The subgraphs it enters toward its end, innermost first.
    to: Vec<usize>,
}

/// Lay `chart` out, asking `measure` for the size of each node's box,
/// each edge label and each subgraph title.
pub fn layout(chart: &Flowchart, measure: &dyn Fn(Measure<'_>) -> Size) -> Layout {
    let mut layout = Layout {
        size: Size::default(),
        nodes: vec![Rect::default(); chart.nodes.len()],
        edges: vec![Route::default(); chart.edges.len()],
        subgraphs: vec![None; chart.subgraphs.len()],
    };
    if chart.nodes.is_empty() {
        return layout;
    }
    let mut world = World::new(chart, measure);
    world.rank();
    let mut root = world.arrange();
    if world.levels.iter().any(|level| !level.ports.is_empty()) {
        // Again, with each subgraph's ports in the order their edges go
        // outside, so edges between subgraphs don't cross on the way.
        for _ in 0..REFINE {
            let (nodes, frames, origins) = world.position();
            world.anchors = world.outside(&world.pieces(&frames, &origins), &origins);
            world.keys = world.keys(&nodes);
            root = world.arrange();
        }
    }
    let (nodes, frames, origins) = world.position();
    let ends = Ends {
        chart,
        direction: chart.direction,
        nodes: &nodes,
    };
    let loops = route::loops(chart, &nodes, &world.label_sizes);
    let routes = route::routes(&ends, &world.pieces(&frames, &origins), &loops);
    let turn = Turn {
        direction: chart.direction,
        height: root.height,
    };
    layout.size = if world.turned {
        Size::new(root.height, root.width)
    } else {
        root
    };
    layout.nodes = nodes.iter().map(|&rect| turn.rect(rect)).collect();
    for (edge, (points, label)) in routes.into_iter().enumerate() {
        layout.edges[edge] = Route {
            points: points.into_iter().map(|p| turn.point(p)).collect(),
            label: label.map(|rect| turn.rect(rect)),
        };
    }
    for (subgraph, frame) in frames {
        let rect = turn.rect(frame);
        let title = world.titles[subgraph];
        let corner = Point::new(rect.min.x + PAD, rect.min.y + TITLE_TOP);
        layout.subgraphs[subgraph] = Some(Frame {
            rect,
            title: Rect {
                min: corner,
                max: Point::new(corner.x + title.width, corner.y + title.height),
            },
        });
    }
    layout
}

/// Turning the laid-out axes back into the diagram's direction.
struct Turn {
    direction: Direction,
    /// The laid-out height, which a bottom-up or right-to-left diagram
    /// mirrors across.
    height: f32,
}

impl Turn {
    /// Where `point` goes.
    fn point(&self, point: Point) -> Point {
        let mirrored = self.height - point.y;
        match self.direction {
            Direction::TopDown => point,
            Direction::BottomUp => Point::new(point.x, mirrored),
            Direction::LeftRight => Point::new(point.y, point.x),
            Direction::RightLeft => Point::new(mirrored, point.x),
        }
    }

    /// Where `rect` goes.
    fn rect(&self, rect: Rect) -> Rect {
        let (a, b) = (self.point(rect.min), self.point(rect.max));
        Rect {
            min: Point::new(a.x.min(b.x), a.y.min(b.y)),
            max: Point::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }
}

/// Everything the layout learns, level by level.
struct World<'a> {
    chart: &'a Flowchart,
    /// Whether sizes are turned: left to right, or right to left.
    turned: bool,
    gaps: Gaps,
    /// Each node's size, turned.
    node_sizes: Vec<Size>,
    /// Each edge label's size, turned.
    label_sizes: Vec<Option<Size>>,
    /// Each subgraph title's size, as drawn.
    titles: Vec<Size>,
    levels: Vec<Level>,
    /// Each subgraph's level, if it holds any node.
    level_of: Vec<Option<usize>>,
    /// Each node's level and item.
    node_at: Vec<(usize, usize)>,
    /// Each non-empty subgraph's block: its parent level and item.
    block_at: BTreeMap<usize, (usize, usize)>,
    /// Each edge's path, except edges from a node to itself.
    paths: Vec<Option<Path>>,
    /// Each level's item rows, and whether each of its links runs up.
    rows: Vec<(Vec<usize>, Vec<bool>)>,
    /// Each level, placed.
    placed: Vec<Placed>,
    /// Each non-empty subgraph's block size and where its content starts
    /// inside it.
    blocks: BTreeMap<usize, (Size, Point)>,
    /// Where each edge crosses each subgraph's frame, across from the
    /// block's center.
    port_offsets: BTreeMap<(usize, usize), f32>,
    /// Where each edge goes just outside each subgraph it leaves, across
    /// the subgraph's content, as the last pass found it.
    anchors: BTreeMap<(usize, usize), f32>,
    /// Each edge's place across, as the last pass found it, for breaking
    /// ties in ordering; none before a pass has run.
    keys: Vec<f32>,
}

impl<'a> World<'a> {
    /// The levels of `chart`, with everything measured.
    fn new(chart: &'a Flowchart, measure: &dyn Fn(Measure<'_>) -> Size) -> Self {
        let turned = !chart.direction.is_vertical();
        let turn = |size: Size| {
            if turned {
                Size::new(size.height, size.width)
            } else {
                size
            }
        };
        let mut world = Self {
            chart,
            turned,
            gaps: if turned { HORIZONTAL } else { VERTICAL },
            node_sizes: chart
                .nodes
                .iter()
                .map(|node| turn(measure(Measure::Node(node))))
                .collect(),
            label_sizes: chart
                .edges
                .iter()
                .map(|edge| {
                    edge.label
                        .as_deref()
                        .map(|text| turn(measure(Measure::EdgeLabel(text))))
                })
                .collect(),
            titles: chart
                .subgraphs
                .iter()
                .map(|subgraph| measure(Measure::Title(&subgraph.title)))
                .collect(),
            levels: vec![Level::default()],
            level_of: vec![None; chart.subgraphs.len()],
            node_at: Vec::new(),
            block_at: BTreeMap::new(),
            paths: Vec::new(),
            rows: Vec::new(),
            placed: Vec::new(),
            blocks: BTreeMap::new(),
            port_offsets: BTreeMap::new(),
            anchors: BTreeMap::new(),
            keys: vec![0.0; chart.edges.len()],
        };
        for node in 0..chart.nodes.len() {
            let chain = world.chain(chart.nodes[node].subgraph);
            let level = match chain.first() {
                Some(&subgraph) => world.level(subgraph),
                None => 0,
            };
            world.node_at.push((level, world.levels[level].items.len()));
            world.levels[level].items.push(Item::Node(node));
            for (i, &subgraph) in chain.iter().enumerate() {
                if world.block_at.contains_key(&subgraph) {
                    break;
                }
                let parent = match chain.get(i + 1) {
                    Some(&parent) => world.level(parent),
                    None => 0,
                };
                world
                    .block_at
                    .insert(subgraph, (parent, world.levels[parent].items.len()));
                world.levels[parent].items.push(Item::Block(subgraph));
            }
        }
        world.paths = (0..chart.edges.len())
            .map(|edge| world.path(edge))
            .collect();
        world
    }

    /// The subgraphs around one inside `subgraph`, innermost first.
    fn chain(&self, mut subgraph: Option<usize>) -> Vec<usize> {
        let mut chain = Vec::new();
        while let Some(index) = subgraph {
            chain.push(index);
            subgraph = self.chart.subgraphs[index].parent;
        }
        chain
    }

    /// The level of `subgraph`, made when first asked for.
    fn level(&mut self, subgraph: usize) -> usize {
        if let Some(level) = self.level_of[subgraph] {
            return level;
        }
        let level = self.levels.len();
        self.levels.push(Level {
            subgraph: Some(subgraph),
            depth: self.chain(Some(subgraph)).len(),
            ..Level::default()
        });
        self.level_of[subgraph] = Some(level);
        level
    }

    /// How `edge` crosses the levels, recording it as a link where its
    /// ends meet.
    fn path(&mut self, edge: usize) -> Option<Path> {
        let (from, to) = (self.chart.edges[edge].from, self.chart.edges[edge].to);
        if from == to {
            return None;
        }
        let mut from_chain = self.chain(self.chart.nodes[from].subgraph);
        let mut to_chain = self.chain(self.chart.nodes[to].subgraph);
        // Drop the subgraphs both ends are in: the last is where they meet.
        let mut meet = None;
        while let (Some(a), Some(b)) = (from_chain.last(), to_chain.last()) {
            if a != b {
                break;
            }
            meet = Some(*a);
            from_chain.pop();
            to_chain.pop();
        }
        let level = meet.map_or(0, |subgraph| self.level_of[subgraph].unwrap_or_default());
        let item = |node: usize, chain: &[usize]| match chain.last() {
            Some(subgraph) => self.block_at[subgraph].1,
            None => self.node_at[node].1,
        };
        let (from_item, to_item) = (item(from, &from_chain), item(to, &to_chain));
        let links = &mut self.levels[level].links;
        links.push((edge, from_item, to_item));
        Some(Path {
            level,
            link: links.len() - 1,
            from: from_chain,
            to: to_chain,
        })
    }

    /// Rank every level, then give each subgraph a port for every edge
    /// that leaves it, on the side facing the edge's other end.
    fn rank(&mut self) {
        self.rows = self
            .levels
            .iter()
            .map(|level| {
                let links: Vec<Link> = level
                    .links
                    .iter()
                    .map(|&(edge, from, to)| Link {
                        from,
                        to,
                        minlen: 2 * self.chart.edges[edge].length,
                    })
                    .collect();
                rank::rank(level.items.len(), &links)
            })
            .collect();
        for (edge, path) in self.paths.iter().enumerate() {
            let Some(path) = path else { continue };
            let up = self.rows[path.level].1[path.link];
            let (from, to) = (self.chart.edges[edge].from, self.chart.edges[edge].to);
            for (chain, node, top) in [(&path.from, from, up), (&path.to, to, !up)] {
                for (i, &subgraph) in chain.iter().enumerate() {
                    let inner = match i.checked_sub(1) {
                        Some(previous) => self.block_at[&chain[previous]].1,
                        None => self.node_at[node].1,
                    };
                    let level = self.level_of[subgraph].unwrap_or_default();
                    self.levels[level].ports.push((edge, top, inner));
                }
            }
        }
    }

    /// Lay every level out, innermost first, returning the whole
    /// diagram's size.
    fn arrange(&mut self) -> Size {
        let mut order: Vec<usize> = (0..self.levels.len()).collect();
        order.sort_by_key(|&level| std::cmp::Reverse(self.levels[level].depth));
        self.placed = vec![Placed::default(); self.levels.len()];
        for level in order {
            let spec = self.spec(level);
            let placed = arrange::arrange(&spec);
            if let Some(subgraph) = self.levels[level].subgraph {
                self.block(subgraph, &placed);
            }
            self.placed[level] = placed;
        }
        self.placed[0].size
    }

    /// What arranging `level` needs.
    fn spec(&self, level: usize) -> Spec {
        let data = &self.levels[level];
        let (rows, up) = &self.rows[level];
        let offset = |item: usize, edge: usize| match data.items[item] {
            Item::Node(_) => 0.0,
            Item::Block(subgraph) => self.port_offsets[&(subgraph, edge)],
        };
        let items = data
            .items
            .iter()
            .zip(rows)
            .map(|(&item, &row)| match item {
                Item::Node(node) => ItemSpec {
                    size: self.node_sizes[node],
                    row,
                    extra: route::loop_room(self.chart, node, &self.label_sizes),
                },
                Item::Block(subgraph) => ItemSpec {
                    size: self.blocks[&subgraph].0,
                    row,
                    extra: 0.0,
                },
            })
            .collect();
        let edges = data
            .links
            .iter()
            .zip(up)
            .map(|(&(edge, from, to), &up)| {
                let (upper, lower) = if up { (to, from) } else { (from, to) };
                EdgeSpec {
                    upper,
                    lower,
                    label: self.label_sizes[edge],
                    offsets: [offset(upper, edge), offset(lower, edge)],
                    key: self.keys[edge],
                }
            })
            .collect();
        let ports = data
            .ports
            .iter()
            .map(|&(edge, top, item)| PortSpec {
                top,
                item,
                offset: offset(item, edge),
                key: self.keys[edge],
                anchor: data
                    .subgraph
                    .and_then(|subgraph| self.anchors.get(&(subgraph, edge)).copied()),
            })
            .collect();
        let title = data.subgraph.filter(|_| !self.turned).map(|subgraph| {
            let top = self.chart.direction == Direction::TopDown;
            (top, self.titles[subgraph].width + PAD)
        });
        Spec {
            items,
            edges,
            ports,
            title,
            gaps: self.gaps,
        }
    }

    /// The block of `subgraph`, whose inside is `placed`: its padding, with
    /// room for the title on the side drawn on top, and its ports.
    fn block(&mut self, subgraph: usize, placed: &Placed) {
        let title = self.titles[subgraph];
        let band = TITLE_TOP + title.height + TITLE_GAP;
        let (top, bottom, left) = match self.chart.direction {
            Direction::TopDown => (band, PAD, PAD),
            Direction::BottomUp => (PAD, band, PAD),
            Direction::LeftRight | Direction::RightLeft => (PAD, PAD, band),
        };
        let mut inner = placed.size;
        if self.turned {
            inner.height = inner.height.max(title.width);
        } else {
            inner.width = inner.width.max(title.width);
        }
        let size = Size::new(left + inner.width + PAD, top + inner.height + bottom);
        let content = Point::new(
            left + (inner.width - placed.size.width) / 2.0,
            top + (inner.height - placed.size.height) / 2.0,
        );
        let level = self.level_of[subgraph].unwrap_or_default();
        for (&(edge, ..), port) in self.levels[level].ports.iter().zip(&placed.ports) {
            self.port_offsets
                .insert((subgraph, edge), content.x + port.x - size.width / 2.0);
        }
        self.blocks.insert(subgraph, (size, content));
    }

    /// Every node's box, every non-empty subgraph's frame and every
    /// level's top left, in the laid-out axes.
    fn position(&self) -> (Vec<Rect>, BTreeMap<usize, Rect>, Vec<Point>) {
        let mut origins = vec![Point::default(); self.levels.len()];
        let mut order: Vec<usize> = (0..self.levels.len()).collect();
        order.sort_by_key(|&level| self.levels[level].depth);
        let mut nodes = vec![Rect::default(); self.chart.nodes.len()];
        let mut frames = BTreeMap::new();
        for level in order {
            let origin = origins[level];
            for (&item, center) in self.levels[level]
                .items
                .iter()
                .zip(&self.placed[level].items)
            {
                let center = Point::new(origin.x + center.x, origin.y + center.y);
                match item {
                    Item::Node(node) => nodes[node] = Rect::centered(center, self.node_sizes[node]),
                    Item::Block(subgraph) => {
                        let (size, content) = self.blocks[&subgraph];
                        let frame = Rect::centered(center, size);
                        let inside = self.level_of[subgraph].unwrap_or_default();
                        origins[inside] =
                            Point::new(frame.min.x + content.x, frame.min.y + content.y);
                        frames.insert(subgraph, frame);
                    }
                }
            }
        }
        (nodes, frames, origins)
    }

    /// Each edge's route, in pieces, one per level it crosses, top to
    /// bottom in the laid-out axes.
    fn pieces(
        &self,
        frames: &BTreeMap<usize, Rect>,
        origins: &[Point],
    ) -> Vec<Option<route::Edge>> {
        let at = |level: usize, point: Point| {
            Point::new(origins[level].x + point.x, origins[level].y + point.y)
        };
        // Where an edge meets an item: a node by its side, a block where
        // its port crosses the frame.
        let end = |level: usize, item: usize, edge: usize, bottom: bool| match self.levels[level]
            .items[item]
        {
            Item::Node(node) => route::End::Node(node, bottom),
            Item::Block(subgraph) => {
                let frame = frames[&subgraph];
                let x = frame.center().x + self.port_offsets[&(subgraph, edge)];
                route::End::Point(Point::new(
                    x,
                    if bottom { frame.max.y } else { frame.min.y },
                ))
            }
        };
        self.paths
            .iter()
            .enumerate()
            .map(|(edge, path)| {
                let path = path.as_ref()?;
                let up = self.rows[path.level].1[path.link];
                let (_, from, to) = self.levels[path.level].links[path.link];
                let (upper, lower) = if up { (to, from) } else { (from, to) };
                let placed = &self.placed[path.level];
                let middle = route::Piece {
                    start: end(path.level, upper, edge, true),
                    bends: placed.edges[path.link]
                        .iter()
                        .map(|&p| at(path.level, p))
                        .collect(),
                    end: end(path.level, lower, edge, false),
                };
                let port_piece = |subgraph: usize| {
                    let level = self.level_of[subgraph].unwrap_or_default();
                    let ports = &self.levels[level].ports;
                    let index = ports
                        .iter()
                        .position(|port| port.0 == edge)
                        .unwrap_or_default();
                    let (_, top, inner) = ports[index];
                    let port = at(level, self.placed[level].ports[index]);
                    let frame = frames[&subgraph];
                    let mut bends: Vec<Point> = self.placed[level].port_bends[index]
                        .iter()
                        .map(|&p| at(level, p))
                        .collect();
                    if top {
                        bends.insert(0, port);
                        route::Piece {
                            start: route::End::Point(Point::new(port.x, frame.min.y)),
                            bends,
                            end: end(level, inner, edge, false),
                        }
                    } else {
                        bends.push(port);
                        route::Piece {
                            start: end(level, inner, edge, true),
                            bends,
                            end: route::End::Point(Point::new(port.x, frame.max.y)),
                        }
                    }
                };
                let (upper_chain, lower_chain) = if up {
                    (&path.to, &path.from)
                } else {
                    (&path.from, &path.to)
                };
                let mut pieces: Vec<route::Piece> =
                    upper_chain.iter().map(|&s| port_piece(s)).collect();
                pieces.push(middle);
                pieces.extend(lower_chain.iter().rev().map(|&s| port_piece(s)));
                let label = placed.labels[path.link].map(|center| {
                    let size = self.label_sizes[edge].unwrap_or_default();
                    Rect::centered(at(path.level, center), size)
                });
                Some(route::Edge {
                    pieces,
                    reversed: up,
                    label,
                })
            })
            .collect()
    }

    /// Where each edge in `edges` goes just outside each subgraph it
    /// leaves (its first point past the frame), across that subgraph's
    /// content, which starts at `origins`.
    fn outside(
        &self,
        edges: &[Option<route::Edge>],
        origins: &[Point],
    ) -> BTreeMap<(usize, usize), f32> {
        let mut anchors = BTreeMap::new();
        for (edge, (path, routed)) in self.paths.iter().zip(edges).enumerate() {
            let (Some(path), Some(routed)) = (path, routed) else {
                continue;
            };
            let up = self.rows[path.level].1[path.link];
            let (upper, lower) = if up {
                (&path.to, &path.from)
            } else {
                (&path.from, &path.to)
            };
            let across = |subgraph: usize, outside: f32| {
                outside - origins[self.level_of[subgraph].unwrap_or_default()].x
            };
            // The upper subgraphs' pieces come first, innermost first; the
            // lower ones' last, innermost last. Every piece has a bend: its
            // port, or the row between its ends.
            for (i, &subgraph) in upper.iter().enumerate() {
                let outside = routed.pieces[i + 1].bends[0].x;
                anchors.insert((subgraph, edge), across(subgraph, outside));
            }
            let last = routed.pieces.len() - 1;
            for (j, &subgraph) in lower.iter().enumerate() {
                let bends = &routed.pieces[last - j - 1].bends;
                anchors.insert((subgraph, edge), across(subgraph, bends[bends.len() - 1].x));
            }
        }
        anchors
    }

    /// Where each edge runs across, as the last pass placed its two nodes:
    /// halfway between their centers. Edges that tie for a place in a row,
    /// such as two from one node to the same subgraph, take the order of
    /// these, so they neither cross each other nor swap on the way.
    fn keys(&self, nodes: &[Rect]) -> Vec<f32> {
        self.chart
            .edges
            .iter()
            .map(|edge| (nodes[edge.from].center().x + nodes[edge.to].center().x) / 2.0)
            .collect()
    }
}

#[cfg(test)]
mod tests;
