//! The rows of one level's items: cycles broken, longest path from the
//! sources, then a balancing pass that pulls items toward the side with
//! more edges.

use std::collections::VecDeque;

/// An edge between two items that must be at least `minlen` rows apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Link {
    /// Where it starts.
    pub(super) from: usize,
    /// Where it ends.
    pub(super) to: usize,
    /// The fewest rows between its ends.
    pub(super) minlen: usize,
}

/// Each of `count` items' row, from 0, and for each link whether it runs
/// up the page because it closed a cycle.
pub(super) fn rank(count: usize, links: &[Link]) -> (Vec<usize>, Vec<bool>) {
    let reversed = break_cycles(count, links);
    let ends = |i: usize| {
        let link = links[i];
        if reversed[i] {
            (link.to, link.from)
        } else {
            (link.from, link.to)
        }
    };
    let mut outs = vec![Vec::new(); count];
    let mut ins = vec![Vec::new(); count];
    for i in 0..links.len() {
        let (from, to) = ends(i);
        outs[from].push(i);
        ins[to].push(i);
    }
    let order = topological(count, &outs, &ins, &ends);
    let mut rows = vec![0; count];
    for &item in &order {
        for &i in &outs[item] {
            let to = ends(i).1;
            rows[to] = rows[to].max(rows[item] + links[i].minlen);
        }
    }
    // An item with more edges below it than above moves down as far as
    // its lowest successor allows, shortening more edges than it stretches.
    for &item in order.iter().rev() {
        if ins[item].len() < outs[item].len() {
            rows[item] = outs[item]
                .iter()
                .map(|&i| rows[ends(i).1] - links[i].minlen)
                .min()
                .unwrap_or(rows[item]);
        }
    }
    let top = rows.iter().copied().min().unwrap_or_default();
    (rows.iter().map(|row| row - top).collect(), reversed)
}

/// Which links to reverse so the rest form no cycle: the back edges of a
/// depth-first search from each item in turn.
fn break_cycles(count: usize, links: &[Link]) -> Vec<bool> {
    let mut outs = vec![Vec::new(); count];
    for (i, link) in links.iter().enumerate() {
        outs[link.from].push(i);
    }
    // 0: not seen; 1: on the search's path; 2: finished.
    let mut state = vec![0_u8; count];
    let mut reversed = vec![false; links.len()];
    for root in 0..count {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut path = vec![(root, 0)];
        while let Some(&(item, next)) = path.last() {
            let Some(&i) = outs[item].get(next) else {
                state[item] = 2;
                path.pop();
                continue;
            };
            let top = path.len() - 1;
            path[top].1 += 1;
            let to = links[i].to;
            match state[to] {
                0 => {
                    state[to] = 1;
                    path.push((to, 0));
                }
                1 => reversed[i] = true,
                _ => {}
            }
        }
    }
    reversed
}

/// The items in an order where every link runs forward.
fn topological(
    count: usize,
    outs: &[Vec<usize>],
    ins: &[Vec<usize>],
    ends: &dyn Fn(usize) -> (usize, usize),
) -> Vec<usize> {
    let mut waiting: Vec<usize> = ins.iter().map(Vec::len).collect();
    let mut ready: VecDeque<usize> = (0..count).filter(|&item| waiting[item] == 0).collect();
    let mut order = Vec::with_capacity(count);
    while let Some(item) = ready.pop_front() {
        order.push(item);
        for &i in &outs[item] {
            let to = ends(i).1;
            waiting[to] -= 1;
            if waiting[to] == 0 {
                ready.push_back(to);
            }
        }
    }
    order
}

#[cfg(test)]
mod tests;
