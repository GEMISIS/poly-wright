//! An agent's status reads as a badge, a busy flag and a disabled flag, and
//! a dispatch's state as a badge.

use pipeui_core::wellknown::Level;
use serde_json::json;

use super::*;

fn run(title: &str) -> AgentRun {
    AgentRun {
        task: format!("t-{title}"),
        title: title.to_owned(),
        items: vec!["level/a".to_owned()],
    }
}

#[test]
fn a_missing_agent_is_idle_disabled_and_an_error() {
    let status = AgentStatus::missing("artist");
    assert!(!status.busy());
    assert!(status.disabled());
    let badge = status.badge();
    assert_eq!(badge.level, Level::Error);
    assert_eq!(badge.text, "artist: not set up");
    assert_eq!(badge.detail, None);
}

#[test]
fn each_state_has_its_own_badge() {
    let mut status = AgentStatus::missing("artist");
    status.name = Some("Artist".to_owned());
    status.state = AgentState::Ready;
    assert_eq!(status.badge().level, Level::Ok);
    assert_eq!(status.badge().text, "Artist: ready");
    assert!(!status.disabled());
    status.state = AgentState::BeingSetUp;
    assert_eq!(status.badge().level, Level::Pending);
    assert_eq!(status.badge().text, "Artist: being set up");
    status.state = AgentState::Failed;
    status.why = Some("its graph had no image region".to_owned());
    let badge = status.badge();
    assert_eq!(badge.text, "Artist: setup failed");
    assert_eq!(
        badge.detail.as_deref(),
        Some("its graph had no image region")
    );
}

#[test]
fn a_ready_agent_with_runs_going_is_busy_and_says_how_many() {
    let mut status = AgentStatus::missing("artist");
    status.state = AgentState::Ready;
    status.tasks = vec![run("Make art")];
    status.running = 1;
    assert!(status.busy());
    let badge = status.badge();
    assert_eq!(badge.level, Level::Pending);
    assert_eq!(badge.text, "artist: working");
    assert_eq!(badge.detail.as_deref(), Some("Make art"));
    status.tasks.push(run("Make more"));
    status.running = 2;
    status.last = Some(LastRun {
        task: "t0".to_owned(),
        title: "Make art".to_owned(),
        outcome: "succeeded".to_owned(),
        cost_micros: Some(1_091_832),
        ..LastRun::default()
    });
    let badge = status.badge();
    assert_eq!(badge.text, "artist: 2 runs going");
    assert_eq!(
        badge.detail.as_deref(),
        Some("Make art\nMake more\nLast run: Make art (succeeded, $1.09)")
    );
}

#[test]
fn every_port_carries_its_part() {
    let mut status = AgentStatus::missing("artist");
    status.last = Some(LastRun {
        task: "t0".to_owned(),
        title: "Old".to_owned(),
        outcome: "failed".to_owned(),
        cost_micros: None,
        ..LastRun::default()
    });
    let ports = status.ports();
    assert_eq!(ports[0].0, "value");
    assert_eq!(ports[0].1["state"], "missing");
    assert_eq!(ports[0].1["last"]["outcome"], "failed");
    assert_eq!(ports[1].1["level"], "error");
    assert_eq!(ports[1].1["detail"], "Last run: Old (failed)");
    assert_eq!(ports[2], ("busy", json!(false)));
    assert_eq!(ports[3], ("disabled", json!(true)));
    let back: AgentStatus = serde_json::from_value(ports[0].1.clone()).unwrap();
    assert_eq!(back, status);
}

#[test]
fn costs_read_as_dollars_and_cents() {
    assert_eq!(dollars(0), "$0.00");
    assert_eq!(dollars(9_999), "<$0.01");
    assert_eq!(dollars(10_000), "$0.01");
    assert_eq!(dollars(1_091_832), "$1.09");
    assert_eq!(dollars(12_345_678), "$12.35");
}

#[test]
fn a_dispatch_state_is_a_pending_or_warning_badge() {
    let started = DispatchState {
        started: true,
        busy: true,
        task: Some("t1".to_owned()),
        message: "Started Make art".to_owned(),
    };
    assert_eq!(started.badge().level, Level::Pending);
    assert_eq!(started.badge().text, "Started Make art");
    let refused = DispatchState {
        started: false,
        ..started
    };
    assert_eq!(refused.badge().level, Level::Warn);
    let json = serde_json::to_value(&refused).unwrap();
    assert_eq!(json["task"], "t1");
    let back: DispatchState = serde_json::from_value(json).unwrap();
    assert_eq!(back, refused);
}
