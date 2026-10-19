use std::time::Instant;

use polywright_core::worker::NoticeLevel;

use super::*;
use crate::fakes::{ClosedPipe, FakeService, Step};

/// Takes events until it has `want` of them, or fails on the first when
/// `fail` is set.
struct Collect {
    events: Vec<Event>,
    want: usize,
    fail: bool,
    /// How many times `between` ran.
    betweens: usize,
    /// Fail `between` on this call, counting from 1.
    fail_between: Option<usize>,
}

impl Collect {
    fn wanting(want: usize) -> Self {
        Self {
            events: Vec::new(),
            want,
            fail: false,
            betweens: 0,
            fail_between: None,
        }
    }
}

impl Listener for Collect {
    fn event(&mut self, event: Event) -> anyhow::Result<()> {
        anyhow::ensure!(!self.fail, "the listener refused {event:?}");
        self.events.push(event);
        Ok(())
    }

    fn between(&mut self) -> anyhow::Result<()> {
        self.betweens += 1;
        anyhow::ensure!(
            self.fail_between != Some(self.betweens),
            "the user typed /oops"
        );
        Ok(())
    }

    fn done(&self) -> bool {
        self.events.len() >= self.want
    }
}

fn ready() -> Event {
    Event::ProjectStateReady
}

#[test]
fn a_rung_bell_wakes_the_next_wait_at_once_and_then_resets() {
    let bell = Doorbell::default();
    let repaint = bell.repaint();
    repaint();
    let started = Instant::now();
    bell.wait(Duration::from_secs(30));
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the ring was kept"
    );

    // Reset by that wait, so the next one times out.
    let started = Instant::now();
    bell.wait(Duration::from_millis(5));
    assert!(started.elapsed() >= Duration::from_millis(5));
}

#[test]
fn a_ring_from_another_clone_counts() {
    let bell = Doorbell::default();
    bell.clone().ring();
    bell.wait(Duration::from_secs(30));
}

#[test]
fn send_reports_a_stopped_service() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    assert!(send(&link, Command::LoadSetup).is_ok());
    service.stop();
    let err = send(&link, Command::LoadSetup).unwrap_err();
    assert_eq!(err.to_string(), SERVICE_STOPPED);
}

#[test]
fn a_listener_that_is_already_done_takes_nothing() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.emit(ready());
    let mut listener = Collect::wanting(0);
    pump(&link, &|| service.wait(), &mut listener).unwrap();
    assert!(listener.events.is_empty());
    assert_eq!(link.drain(), [ready()], "the event is still there");
}

#[test]
fn pending_events_are_taken_without_waiting() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.emit(ready());
    service.emit(Event::ProjectStateReady);
    let mut listener = Collect::wanting(2);
    pump(&link, &|| service.wait(), &mut listener).unwrap();
    assert_eq!(listener.events.len(), 2);
    assert_eq!(service.waits.get(), 0);
}

#[test]
fn an_idle_service_is_probed_then_waited_on() {
    let service = FakeService::silent(vec![Step::Emit(Vec::new()), Step::Emit(vec![ready()])]);
    let link = service.link();
    let mut listener = Collect::wanting(1);
    pump(&link, &|| service.wait(), &mut listener).unwrap();
    assert_eq!(listener.events, [ready()]);
    assert_eq!(service.waits.get(), 2);
    assert_eq!(service.probes.get(), 2, "one probe before each wait");
    assert_eq!(listener.betweens, 4, "before every check of done");
}

#[test]
fn a_failure_between_events_ends_the_wait() {
    let service = FakeService::silent(vec![Step::Emit(Vec::new())]);
    let link = service.link();
    let mut listener = Collect {
        fail_between: Some(2),
        ..Collect::wanting(1)
    };
    let err = pump(&link, &|| service.wait(), &mut listener).unwrap_err();
    assert_eq!(err.to_string(), "the user typed /oops");
    assert_eq!(service.waits.get(), 1, "it ran after the first wait");
}

#[test]
fn a_stopped_service_fails_the_wait_without_waiting() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.stop();
    let mut listener = Collect::wanting(1);
    let err = pump(&link, &|| service.wait(), &mut listener).unwrap_err();
    assert_eq!(err.to_string(), SERVICE_STOPPED);
    assert_eq!(service.waits.get(), 0);
}

#[test]
fn events_sent_before_the_service_stopped_are_still_taken() {
    let service = FakeService::silent(vec![Step::Emit(vec![ready()]), Step::Stop]);
    let link = service.link();
    let mut listener = Collect::wanting(2);
    let err = pump(&link, &|| service.wait(), &mut listener).unwrap_err();
    assert_eq!(err.to_string(), SERVICE_STOPPED);
    assert_eq!(listener.events, [ready()]);
}

#[test]
fn a_listener_error_ends_the_wait() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.emit(ready());
    let mut listener = Collect {
        fail: true,
        ..Collect::wanting(1)
    };
    let err = pump(&link, &|| service.wait(), &mut listener).unwrap_err();
    assert_eq!(err.to_string(), "the listener refused ProjectStateReady");
}

#[test]
fn notices_have_a_prefix_per_level() {
    assert_eq!(notice_prefix(NoticeLevel::Info), "note");
    assert_eq!(notice_prefix(NoticeLevel::Warning), "warning");
    assert_eq!(notice_prefix(NoticeLevel::Error), "error");
}

#[test]
fn text_is_written_and_flushed_or_the_failure_named() {
    let mut out = Vec::new();
    write_text(&mut out, "hello\n").unwrap();
    assert_eq!(out, b"hello\n");
    let err = write_text(&mut ClosedPipe, "hello\n").unwrap_err();
    assert_eq!(
        format!("{err:#}"),
        "could not write the output: broken pipe"
    );
}

#[test]
fn a_request_names_its_project() {
    let project = Project {
        root: std::path::PathBuf::from("/work/todo-web"),
        name: "todo-web".to_string(),
    };
    let profile = polywright_core::profile::Profile::real(Default::default());
    let request = ServiceRequest {
        project: project.clone(),
        profile: profile.clone(),
    };
    assert_eq!(request.clone(), ServiceRequest { project, profile });
}
