//! Backpressure: a chatty child on real threads, and the coalescer.

use std::sync::Arc;

use super::*;
use crate::driver::present::Coalescer;
use crate::payload::Payload;

/// Runs each job on its own thread.
struct Threads;

impl Spawner for Threads {
    fn spawn(&self, name: &str, job: Box<dyn FnOnce() + Send>) {
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(job)
            .unwrap();
    }
}

#[test]
fn a_chatty_child_blocks_rather_than_losing_output() {
    let rig = rig_with(FakeFs::new(), FakeTransforms::new(), Arc::new(Threads));
    let line = "x".repeat(99) + "\n";
    let mut events: Vec<StreamEvent> = (0..5000).map(|_| stdout(&line)).collect();
    events.push(exited(0));
    rig.runner.script(&["chatty"], events);
    rig.driver.open(
        "p",
        super::command_graph(&["chatty"], "build"),
        EngineMode::Live,
    );
    rig.driver.element("p", event("button", "click", json!({})));
    let all = rig.updates_until(|u| super::run_state(u, "succeeded"));
    // Later chunks may still be waiting for their presentation.
    let mut text = streamed(&all, "out", "stdout");
    while text.len() < 500_000 {
        let more =
            rig.updates_until(|u| matches!(u, Update::Port { port, .. } if port == "stdout"));
        text += &streamed(&more, "out", "stdout");
    }
    assert_eq!(text, line.repeat(5000));
}

/// A port update.
fn update(port: &str, signal: Signal) -> Update {
    Update::Port {
        node: "n".to_owned(),
        port: port.to_owned(),
        signal,
    }
}

#[test]
fn the_coalescer_keeps_the_latest_value_and_joins_chunks_within_the_cap() {
    let mut present = Coalescer::default();
    assert!(present.is_empty());
    let value = |v: i64| Signal::Value(Payload::json(&json!(v)));
    let chunk = |text: &str| Signal::Chunk(Payload::text(text));
    present.push(update("v", value(1)));
    present.push(update("log", chunk("a")));
    present.push(update("log", chunk("b")));
    present.push(update("v", value(2)));
    present.push(Update::State {
        node: "n".to_owned(),
        state: NodeState::Idle,
    });
    present.push(update("log", chunk("c")));
    // A chunk of another type isn't joined.
    present.push(update("log", Signal::Chunk(Payload::json(&json!(1)))));
    present.push(update("e", Signal::Event(Payload::json(&json!(1)))));
    present.push(update("e", Signal::Event(Payload::json(&json!(2)))));
    assert_eq!(
        present.take(),
        vec![
            update("v", value(2)),
            update("log", chunk("ab")),
            Update::State {
                node: "n".to_owned(),
                state: NodeState::Idle
            },
            update("log", chunk("c")),
            update("log", Signal::Chunk(Payload::json(&json!(1)))),
            update("e", Signal::Event(Payload::json(&json!(1)))),
            update("e", Signal::Event(Payload::json(&json!(2)))),
        ]
    );
    assert!(present.is_empty());
    // Past the cap a stream waits, and so does that port's next update.
    let big = "y".repeat(MAX_FLUSH_BYTES + 10);
    present.push(update("log", chunk(&big)));
    present.push(update("log", value(3)));
    present.push(update("other", value(4)));
    let first = present.take();
    assert_eq!(first.len(), 2);
    assert_eq!(first[0], update("log", chunk(&"y".repeat(MAX_FLUSH_BYTES))));
    assert_eq!(first[1], update("other", value(4)));
    assert_eq!(
        present.take(),
        vec![
            update("log", chunk(&"y".repeat(10))),
            update("log", value(3))
        ]
    );
    // A port already at the cap holds everything after it.
    present.push(update("log", chunk(&"z".repeat(MAX_FLUSH_BYTES))));
    present.push(update("x", value(1)));
    present.push(update("log", chunk("more")));
    assert_eq!(present.take().len(), 2);
    assert_eq!(present.take(), vec![update("log", chunk("more"))]);
}
