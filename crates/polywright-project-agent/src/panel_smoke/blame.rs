//! Where a value stopped: for a control that reaches a sink that never
//! fired, the first transform on the way whose output stayed empty.
//!
//! "Never reached the sink" sends a builder to read every pipe. The smoke
//! run knows more: which transforms ran when the control was used, and
//! whether each produced anything. The value spreads from the control
//! through what produced something; a transform it reaches that did not run,
//! or ran and produced nothing, from which the sink can still be reached, is
//! where it stopped. Transforms on paths the control never exercised are
//! never blamed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Whether `to` can be reached from `from` through `next`.
fn reaches(next: &BTreeMap<String, BTreeSet<String>>, from: &str, to: &str) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::from([from]);
    let mut stack = vec![from];
    while let Some(at) = stack.pop() {
        for step in next.get(at).into_iter().flatten() {
            if step == to {
                return true;
            }
            if seen.insert(step) {
                stack.push(step);
            }
        }
    }
    false
}

/// What stopped the value from `control` on its way to `sink`: the first
/// transform in `transforms` that the value reached but that did not run, or
/// ran and produced nothing (`ran` says, by node, whether it ever
/// produced), with the sink still beyond it.
pub(super) fn stopped(
    next: &BTreeMap<String, BTreeSet<String>>,
    transforms: &BTreeSet<String>,
    ran: &BTreeMap<String, bool>,
    control: &str,
    sink: &str,
) -> String {
    let mut came: BTreeMap<&str, &str> = BTreeMap::new();
    let mut queue: VecDeque<&str> = VecDeque::from([control]);
    let mut stuck: Vec<&str> = Vec::new();
    while let Some(at) = queue.pop_front() {
        for step in next.get(at).into_iter().flatten() {
            let step = step.as_str();
            if step == control || came.contains_key(step) {
                continue;
            }
            came.insert(step, at);
            let produced = ran.get(step) == Some(&true);
            if transforms.contains(step) && !produced {
                stuck.push(step);
            } else if step != sink {
                queue.push_back(step);
            }
        }
    }
    let blamed = stuck.into_iter().find(|node| reaches(next, node, sink));
    let Some(node) = blamed else {
        let last = came.get(sink).copied().unwrap_or(control);
        return format!(
            "every transform it reached produced a value, so check that `{last}`'s output is \
             piped to the port `{sink}` accepts (pipe `{last}.<port>` to `{sink}.<port>`)"
        );
    };
    let before = came.get(node).copied().unwrap_or(control);
    match ran.get(node) {
        Some(_) => format!(
            "the transform `{node}` ran but its output stayed empty: its `run` must return a \
             value for each output port it declares, for the inputs this control sends"
        ),
        None => format!(
            "the transform `{node}` never ran: nothing reached it from `{before}`, or it waits \
             for another input nothing sends (list that input in its `fire`, or make it optional)"
        ),
    }
}
