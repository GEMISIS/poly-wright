//! Host sources and sinks through a real driver: subscriptions, values
//! handed over (asking first where the kind says to), and what comes back.

use super::*;
use crate::engine::tests::hosted::{RECORDS_MIME, hosted};
use crate::payload::Payload;

/// A named payload of JSON typed `mime`.
fn named(port: &str, mime: &str, value: Value) -> Named {
    Named {
        port: port.to_owned(),
        payload: Payload::json_as(crate::mime::Mime::parse(mime).unwrap(), &value),
    }
}

/// Wait until the host has a live subscription.
fn subscribed(rig: &Rig) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.host.subscribed().is_empty() {
        assert!(Instant::now() < deadline, "never subscribed");
        rig.pump();
    }
}

/// Wait until the host was sent `count` values.
fn sent(rig: &Rig, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.host.sent().len() < count {
        assert!(Instant::now() < deadline, "sent {:?}", rig.host.sent());
        rig.pump();
    }
}

#[test]
fn a_host_source_reaches_elements_until_its_panel_closes() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.driver.open("p", hosted(), EngineMode::Live);
    subscribed(&rig);
    assert_eq!(rig.host.subscribed()[0].node, "rows");
    let rows = json!([{"key": "shot/a"}]);
    rig.host
        .emit("rows", Ok(vec![named("value", RECORDS_MIME, rows.clone())]));
    rig.value_at("list.value", rows);
    rig.driver.close("p");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !rig.host.subscribed().is_empty() {
        assert!(Instant::now() < deadline, "never unsubscribed");
        rig.pump();
    }
    rig.driver.shutdown().join().unwrap();
}

#[test]
fn a_subscription_that_fails_is_an_issue_on_its_source() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.host
        .fail_subscribe(PortError::new(PortErrorKind::Denied, "no records here"));
    rig.driver.open("p", hosted(), EngineMode::Live);
    rig.updates_until(|update| {
        matches!(update, Update::Issue { node, issue: Some(issue) }
            if node == "rows" && issue.message == "no records here")
    });
    rig.driver.shutdown().join().unwrap();
}

#[test]
fn host_sinks_act_at_once_or_after_the_user_allows_them() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.runner.approve_with(Approval::Ask);
    rig.driver.open("p", hosted(), EngineMode::Live);
    // A sink with no category acts at once, and what it returns shows.
    rig.host.answer(Ok(vec![named(
        "saved",
        "application/json",
        json!({"key": "shot/a"}),
    )]));
    rig.driver
        .element("p", event("save-it", "click", json!({})));
    rig.value_at("shown.value", json!({"key": "shot/a"}));
    assert_eq!(rig.host.sent()[0].0.node, "keep");
    // One that asks waits for the user.
    rig.driver
        .element("p", event("drop-it", "click", json!({})));
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let Some(DriverEvent::Approval { request, .. }) = events.last() else {
        unreachable!()
    };
    assert_eq!(request.command.title, "Remove the record");
    assert!(!request.can_remember());
    assert_eq!(rig.host.sent().len(), 1);
    rig.driver
        .approve("p", request.run, ApprovalAnswer::RunOnce);
    sent(&rig, 2);
    assert_eq!(rig.host.sent()[1].0.node, "drop");
    // Denied, it does nothing.
    rig.driver
        .element("p", event("drop-it", "click", json!({})));
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let Some(DriverEvent::Approval { request, .. }) = events.last() else {
        unreachable!()
    };
    rig.driver.approve("p", request.run, ApprovalAnswer::Deny);
    rig.updates_until(|update| {
        matches!(update, Update::State { node, state: NodeState::Failed(_) } if node == "drop")
    });
    assert_eq!(rig.host.sent().len(), 2);
    rig.driver.shutdown().join().unwrap();
}
