//! Where a value stopped: for a control that reaches a sink that never
//! fired, the first transform on the way whose output stayed empty.
//!
//! "Never reached the sink" sends a builder to read every pipe. The smoke
//! run knows more: which transforms ran when the control was used, and
//! whether each produced anything. The first that didn't is where the value
//! stopped, so that is what the error names.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The shortest chain of nodes from `from` to `to` through `next`, both
/// ends included; empty when there is none.
pub(super) fn chain(
    next: &BTreeMap<String, BTreeSet<String>>,
    from: &str,
    to: &str,
) -> Vec<String> {
    let mut came: BTreeMap<&str, &str> = BTreeMap::new();
    let mut queue: VecDeque<&str> = VecDeque::from([from]);
    while let Some(at) = queue.pop_front() {
        if at == to {
            break;
        }
        for step in next.get(at).into_iter().flatten() {
            if step != from && !came.contains_key(step.as_str()) {
                came.insert(step, at);
                queue.push_back(step);
            }
        }
    }
    let mut path = vec![to];
    while let Some(&before) = path.last().and_then(|at| came.get(at)) {
        path.push(before);
    }
    path.reverse();
    match path.first() {
        Some(&first) if first == from && path.len() > 1 => {
            path.into_iter().map(str::to_owned).collect()
        }
        _ => Vec::new(),
    }
}

/// What stopped the value from `control` on its way to `sink` along
/// `path`: the first transform in `transforms` that did not run, or ran
/// and produced nothing (`ran` says, by node, whether it ever produced).
pub(super) fn stopped_at(
    path: &[String],
    transforms: &BTreeSet<String>,
    ran: &BTreeMap<String, bool>,
    control: &str,
    sink: &str,
) -> String {
    let blamed = path
        .iter()
        .enumerate()
        .find(|(_, node)| transforms.contains(*node) && ran.get(*node) != Some(&true));
    let Some((at, node)) = blamed else {
        let last = path.iter().rev().nth(1).map_or(control, String::as_str);
        return format!(
            "every transform on the way produced a value, so check that `{last}`'s output is \
             piped to the port `{sink}` accepts (pipe `{last}.<port>` to `{sink}.<port>`)"
        );
    };
    let before = at.checked_sub(1).and_then(|i| path.get(i));
    let before = before.map_or(control, String::as_str);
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
