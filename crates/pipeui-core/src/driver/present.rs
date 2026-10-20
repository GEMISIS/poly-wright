//! Coalescing one panel's updates between presentations.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::MAX_FLUSH_BYTES;
use crate::engine::Update;
use crate::payload::{Payload, Signal};

/// One panel's updates waiting to be presented.
#[derive(Debug, Default)]
pub(super) struct Coalescer {
    /// The updates, in order.
    queue: Vec<Update>,
}

/// The element port an update is for, if it is a port update.
fn port_of(update: &Update) -> Option<(&str, &str)> {
    match update {
        Update::Port { node, port, .. } => Some((node, port)),
        _ => None,
    }
}

impl Coalescer {
    /// Whether nothing waits.
    pub(super) fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Add `update`: a value replaces the port's last update when that was
    /// a value too; a chunk joins the update just before it when that was
    /// a chunk of the same type on the same port.
    pub(super) fn push(&mut self, update: Update) {
        let at = port_of(&update);
        if let Update::Port {
            signal: Signal::Value(_),
            ..
        } = &update
            && let Some(last) = self
                .queue
                .iter_mut()
                .rev()
                .find(|queued| port_of(queued) == at)
            && matches!(
                last,
                Update::Port {
                    signal: Signal::Value(_),
                    ..
                }
            )
        {
            *last = update;
            return;
        }
        if let (
            Some(Update::Port {
                node,
                port,
                signal: Signal::Chunk(before),
            }),
            Update::Port {
                signal: Signal::Chunk(chunk),
                ..
            },
        ) = (self.queue.last_mut(), &update)
            && Some((node.as_str(), port.as_str())) == at
            && before.mime == chunk.mime
        {
            let joined = [&before.data[..], &chunk.data[..]].concat();
            *before = Payload::new(chunk.mime.clone(), Arc::from(joined));
            return;
        }
        self.queue.push(update);
    }

    /// What to present now: everything, except that a port's stream gets
    /// at most [`MAX_FLUSH_BYTES`]; the rest of it, and that port's later
    /// updates, wait for the next presentation.
    pub(super) fn take(&mut self) -> Vec<Update> {
        let mut sent: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut now = Vec::new();
        let mut later = Vec::new();
        for update in std::mem::take(&mut self.queue) {
            let Some((node, port)) = port_of(&update) else {
                now.push(update);
                continue;
            };
            let key = (node.to_owned(), port.to_owned());
            let used = sent.get(&key).copied().unwrap_or(0);
            if used >= MAX_FLUSH_BYTES {
                later.push(update);
                continue;
            }
            let Update::Port {
                node,
                port,
                signal: Signal::Chunk(chunk),
            } = update
            else {
                now.push(update);
                continue;
            };
            let room = MAX_FLUSH_BYTES - used;
            let (head, tail) = chunk.data.split_at(room.min(chunk.len()));
            sent.insert(key, used + head.len());
            let part = |data: &[u8]| Update::Port {
                node: node.clone(),
                port: port.clone(),
                signal: Signal::Chunk(Payload::new(chunk.mime.clone(), Arc::from(data))),
            };
            now.push(part(head));
            if !tail.is_empty() {
                later.push(part(tail));
            }
        }
        self.queue = later;
        now
    }
}
