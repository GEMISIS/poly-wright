//! The host with recording webviews: deliveries, the replay, emits and
//! their checks, and live reload.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use crate::payload::{Payload, PortMode};
use panel_spec::mime::Mime;
use serde_json::{Value, json};

use super::*;
use crate::PixelRect;
use crate::page::{PROPOSE_PORT, Port, Ports, SLICE_PORT, file_ref};
use crate::tests::{URLS, builtin_page, panel_page, site_page};
use crate::views::{Placement, Surface};

/// What every fake webview was told, in order, as `<key> <call>`.
type Log = Rc<RefCell<Vec<String>>>;

struct Fake {
    key: String,
    log: Log,
}

impl PanelView for Fake {
    fn set_bounds(&self, _: PixelRect) {}
    fn set_visible(&self, _: bool) {}
    fn evaluate(&self, script: &str) {
        self.log.borrow_mut().push(format!("{} {script}", self.key));
    }
    fn focus_parent(&self) {}
}

struct Rig {
    host: Host<Fake>,
    log: Log,
    scripts: Vec<(String, Option<String>)>,
}

impl Rig {
    fn new() -> Self {
        Self {
            host: Host::new(URLS),
            log: Log::default(),
            scripts: Vec::new(),
        }
    }

    fn sync(&mut self, pages: &[WebPage]) {
        let frame = Frame {
            surfaces: pages
                .iter()
                .map(|page| Surface {
                    page: page.clone(),
                    placement: Placement::Show(PixelRect {
                        x: 0,
                        y: 0,
                        width: 10,
                        height: 10,
                    }),
                })
                .collect(),
            theme: Theme::default(),
            pressed_outside: false,
            now: 1.0,
        };
        let log = Rc::clone(&self.log);
        let scripts = &mut self.scripts;
        let failures = self.host.sync(&frame, &mut |page, script| {
            scripts.push((page.key.clone(), script));
            Ok(Fake {
                key: page.key.clone(),
                log: Rc::clone(&log),
            })
        });
        assert!(failures.is_empty());
    }

    fn post(&self, page: &WebPage, body: Value) {
        let url = URLS.page_url(page);
        self.host
            .messenger()
            .post(&page.key, &url, body.to_string());
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.borrow_mut())
    }
}

fn video() -> WebPage {
    let mut page = builtin_page(Path::new("/p"), "deck:clip", "video");
    page.ports = Ports {
        accepts: vec![
            Port::new(
                "src",
                &["video/*", "application/vnd.pipeui.file-ref+json"],
                PortMode::Value,
            ),
            Port::new("seek", &["application/json"], PortMode::Event),
        ],
        emits: vec![
            Port::new("time", &["application/json"], PortMode::Value),
            Port::new("click", &[EVENT], PortMode::Event),
        ],
    };
    page.seeds = vec![("src".to_owned(), file_ref("media/a.mp4"))];
    page
}

fn webview() -> WebPage {
    let mut page = panel_page(Path::new("/p"), &[], &[]);
    page.ports = Ports {
        accepts: vec![Port::new("data", &["application/json"], PortMode::Value)],
        emits: vec![Port::new("ready", &[EVENT], PortMode::Event)],
    };
    page
}

fn deliver_line(key: &str, value: Value) -> String {
    format!("{key} window.__pipeui_host&&window.__pipeui_host.deliver({value});")
}

#[test]
fn pages_get_the_bridge_with_their_ports_but_a_site_gets_none() {
    let mut rig = Rig::new();
    rig.sync(&[video(), site_page(Path::new("/p"), "site", true)]);
    let (key, script) = &rig.scripts[0];
    assert_eq!(key, "deck:clip");
    let script = script.as_deref().expect("a bridge");
    assert!(script.contains(r#""emits":{"click""#), "{script}");
    assert_eq!(rig.scripts[1], ("site:preview".to_owned(), None));
    assert_eq!(rig.host.views(), ["deck:clip", "site:preview"]);
    assert_eq!(rig.host.urls(), URLS);
    assert_eq!(rig.host.server().urls(), URLS);
    assert_eq!(rig.host.stats().views, 2);
    assert_eq!(rig.host.next_wake(), None);
    assert_eq!(rig.host.focused(), None);
}

#[test]
fn values_wait_for_ready_then_flow() {
    let mut rig = Rig::new();
    let page = video();
    rig.sync(std::slice::from_ref(&page));
    let seek = Signal::Event(Payload::json(&json!(2.5)));
    rig.host
        .deliver("deck:clip", "seek", &seek)
        .expect("delivered");
    assert!(rig.take_log().is_empty(), "not listening yet");
    assert!(!rig.host.is_ready("deck:clip"));
    rig.post(&page, json!({"t": "hello"}));
    rig.post(&page, json!({"t": "ready"}));
    assert!(
        rig.host.drain().is_empty(),
        "a built-in page declares no ready"
    );
    assert!(rig.host.is_ready("deck:clip"));
    let log = rig.take_log();
    assert_eq!(log.len(), 2, "{log:?}");
    assert!(log[0].contains("__pipeui_host.theme("));
    assert_eq!(
        log[1],
        deliver_line(
            "deck:clip",
            json!({"port": "src", "seq": 1, "mime": "video/mp4", "encoding": "url",
                   "data": "polywright://pipe/deck%3Aclip/src/1/a.mp4", "name": "a.mp4"})
        )
    );
    rig.host
        .deliver("deck:clip", "seek", &seek)
        .expect("delivered");
    assert_eq!(
        rig.take_log(),
        [deliver_line(
            "deck:clip",
            json!({"port": "seek", "seq": 2, "mime": "application/json", "encoding": "json", "data": 2.5})
        )]
    );
    assert_eq!(
        rig.host.deliver("deck:clip", "rate", &seek),
        Err("deck:clip accepts no port \"rate\"".to_owned())
    );
    let bad = Signal::Value(Payload::json_as(
        Mime::parse("application/vnd.pipeui.file-ref+json").expect("mime"),
        &json!({"path": "/etc/passwd"}),
    ));
    assert!(rig.host.deliver("deck:clip", "src", &bad).is_err());
    // Loading again forgets readiness.
    rig.post(&page, json!({"t": "hello"}));
    rig.host.drain();
    assert!(!rig.host.is_ready("deck:clip"));
}

#[test]
fn a_webview_that_declared_ready_tells_the_panel() {
    let mut rig = Rig::new();
    let page = webview();
    rig.sync(std::slice::from_ref(&page));
    rig.post(&page, json!({"t": "ready"}));
    let emitted = rig.host.drain();
    assert_eq!(emitted.len(), 1);
    assert_eq!(
        (emitted[0].key.as_str(), emitted[0].port.as_str()),
        ("model:map", "ready")
    );
    let Signal::Event(payload) = &emitted[0].signal else {
        panic!("an event");
    };
    assert_eq!(payload.mime, Mime::parse(EVENT).expect("mime"));
    assert_eq!(payload.as_json().expect("json")["type"], json!("ready"));
}

#[test]
fn a_flood_of_emits_is_read_a_budget_per_frame() {
    let mut rig = Rig::new();
    let page = webview();
    rig.sync(std::slice::from_ref(&page));
    let flood = crate::inbox::TAKE_MESSAGES + 5;
    for _ in 0..flood {
        rig.post(&page, json!({"t": "ready"}));
    }
    assert_eq!(rig.host.drain().len(), crate::inbox::TAKE_MESSAGES);
    assert_eq!(rig.host.next_wake(), Some(0.0), "the rest next frame");
    assert_eq!(rig.host.drain().len(), 5);
    assert_eq!(rig.host.next_wake(), None);
}

#[test]
fn emits_are_checked_and_refusals_reach_the_console() {
    let mut rig = Rig::new();
    let page = video();
    rig.sync(std::slice::from_ref(&page));
    rig.post(
        &page,
        json!({"t": "emit", "port": "time", "mime": "application/json", "encoding": "json", "data": 1.5}),
    );
    rig.post(
        &page,
        json!({"t": "emit", "port": "seek", "mime": "application/json", "encoding": "json", "data": 1}),
    );
    rig.post(&page, json!({"t": "launch"}));
    rig.post(&page, json!({"t": "focus"}));
    let emitted = rig.host.drain();
    assert_eq!(
        emitted,
        [Emitted {
            key: "deck:clip".to_owned(),
            port: "time".to_owned(),
            signal: Signal::Value(Payload::json(&json!(1.5))),
        }]
    );
    assert_eq!(rig.host.focused(), Some("deck:clip"));
    let log = rig.take_log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(
        log[0].contains("__pipeui_host.refused({\"port\":\"seek\""),
        "{log:?}"
    );
    let problems = rig.host.take_problems();
    assert_eq!(problems.len(), 2);
    assert!(problems[0].why.contains("declares no output port \"seek\""));
    assert!(problems[1].why.contains("\"launch\" is not a message"));
    assert!(rig.host.take_problems().is_empty());
    rig.post(&page, json!({"t": "blur"}));
    rig.host.drain();
    assert_eq!(rig.host.focused(), None);
}

#[test]
fn a_burst_of_values_is_coalesced_to_the_latest_but_every_event_passes() {
    let mut rig = Rig::new();
    let page = video();
    rig.sync(std::slice::from_ref(&page));
    for n in 0..60 {
        rig.post(
            &page,
            json!({"t": "emit", "port": "time", "mime": "application/json", "encoding": "json", "data": n}),
        );
        if n % 20 == 0 {
            rig.post(
                &page,
                json!({"t": "emit", "port": "click", "mime": EVENT, "encoding": "json", "data": {"type": "click", "value": n}}),
            );
        }
    }
    let emitted = rig.host.drain();
    let seen: Vec<(String, String)> = emitted
        .iter()
        .map(|emit| {
            let payload = emit.signal.payload().expect("a payload");
            (
                emit.port.clone(),
                payload.as_text().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let want = [
        ("click", r#"{"type":"click","value":0}"#),
        ("click", r#"{"type":"click","value":20}"#),
        ("click", r#"{"type":"click","value":40}"#),
        ("time", "59"),
    ]
    .map(|(port, text)| (port.to_owned(), text.to_owned()));
    assert_eq!(seen, want);
}

#[test]
fn messages_from_elsewhere_or_closed_views_are_dropped() {
    let mut rig = Rig::new();
    rig.sync(&[video()]);
    let messenger = rig.host.messenger();
    let ready = json!({"t": "ready"}).to_string();
    messenger.post("deck:clip", "https://evil.example/", ready.clone());
    messenger.post("deck:gone", "polywright://builtin/video/index.html", ready);
    assert!(rig.host.drain().is_empty());
    assert!(rig.take_log().is_empty());
    assert!(!rig.host.is_ready("deck:clip"));
}

#[test]
fn a_served_site_cannot_talk_to_the_host() {
    let mut rig = Rig::new();
    let mut site = site_page(Path::new("/p"), "site", true);
    site.ports = Ports {
        accepts: Vec::new(),
        emits: vec![Port::new("go", &["application/json"], PortMode::Event)],
    };
    rig.sync(std::slice::from_ref(&site));
    rig.take_log();
    rig.post(&site, json!({"t": "hello"}));
    rig.post(&site, json!({"t": "ready"}));
    rig.post(
        &site,
        json!({"t": "emit", "port": "go", "mime": "application/json", "encoding": "json", "data": 1}),
    );
    rig.post(&site, json!({"t": "nonsense"}));
    assert!(rig.host.drain().is_empty(), "no emit from a site");
    assert!(rig.take_log().is_empty(), "nothing is run in it");
    assert!(rig.host.take_problems().is_empty());
    assert!(!rig.host.is_ready("site:preview"));
}

#[test]
fn a_site_with_the_panel_bridge_is_handed_its_slice_and_proposes() {
    let mut rig = Rig::new();
    let mut site = site_page(Path::new("/p"), "web", true);
    site.ports = Ports::panel_bridge();
    assert!(site.has_bridge());
    rig.sync(std::slice::from_ref(&site));
    let script = rig.scripts[0].1.as_deref().expect("a bridge");
    assert!(script.contains(r#"Object.defineProperty(window, "pw""#));
    assert!(script.contains(r#""accepts":{"slice""#), "{script}");
    rig.take_log();
    let slice = Signal::Value(Payload::json(&json!({"kind": "item"})));
    rig.host
        .deliver("site:preview", SLICE_PORT, &slice)
        .unwrap();
    assert!(rig.take_log().is_empty(), "held until the page listens");
    rig.post(&site, json!({"t": "hello"}));
    rig.post(&site, json!({"t": "ready"}));
    let proposed = json!([{"op": "SetField", "item": "a/b", "path": "/x", "value": 1}]);
    rig.post(
        &site,
        json!({"t": "emit", "port": PROPOSE_PORT, "mime": "application/json", "encoding": "json", "data": proposed}),
    );
    let emitted = rig.host.drain();
    assert_eq!(emitted.len(), 1);
    assert_eq!(emitted[0].port, PROPOSE_PORT);
    assert_eq!(
        emitted[0].signal.payload().unwrap().as_json().unwrap(),
        proposed
    );
    let log = rig.take_log();
    assert!(
        log.iter().any(|line| line.contains(r#""port":"slice""#)),
        "{log:?}"
    );
    assert!(rig.host.is_ready("site:preview"));
}

#[test]
fn a_replay_that_cant_be_handed_over_is_a_problem() {
    let mut rig = Rig::new();
    let mut page = video();
    page.seeds = vec![(
        "src".to_owned(),
        Payload::json_as(
            Mime::parse("application/vnd.pipeui.file-ref+json").expect("mime"),
            &json!({"path": "../x"}),
        ),
    )];
    rig.sync(std::slice::from_ref(&page));
    rig.post(&page, json!({"t": "ready"}));
    rig.host.drain();
    let problems = rig.host.take_problems();
    assert_eq!(problems.len(), 1);
    assert!(problems[0].why.starts_with("src: ../x: "), "{problems:?}");
}

#[test]
fn a_pages_problems_are_kept_until_it_reloads_or_closes() {
    let mut rig = Rig::new();
    let page = webview();
    let key = page.key.clone();
    rig.sync(std::slice::from_ref(&page));
    rig.post(&page, json!({"t": "hello"}));
    rig.host.drain();
    assert!(
        rig.host.take_page_problems().is_empty(),
        "a first load changes nothing"
    );
    let error = json!({"t": "problem", "kind": "error", "text": "x is not defined"});
    rig.post(&page, error.clone());
    rig.post(&page, error);
    rig.post(
        &page,
        json!({"t": "problem", "kind": "csp-inline", "text": "onclick"}),
    );
    rig.host.drain();
    let reported = rig.host.take_page_problems();
    assert_eq!(reported.len(), 1);
    assert_eq!(reported[0].key, key);
    let texts: Vec<&str> = reported[0]
        .problems
        .iter()
        .map(|p| p.text.as_str())
        .collect();
    assert_eq!(texts, ["x is not defined", "onclick"]);
    rig.post(
        &page,
        json!({"t": "problem", "kind": "error", "text": "x is not defined"}),
    );
    rig.host.drain();
    assert!(rig.host.take_page_problems().is_empty(), "nothing new");
    rig.post(&page, json!({"t": "hello"}));
    rig.host.drain();
    let reloaded = rig.host.take_page_problems();
    assert_eq!((reloaded.len(), reloaded[0].problems.len()), (1, 0));
    rig.post(
        &page,
        json!({"t": "problem", "kind": "load", "text": "<img> a.png"}),
    );
    rig.host.drain();
    assert_eq!(rig.host.take_page_problems()[0].problems.len(), 1);
    rig.sync(&[]);
    let closed = rig.host.take_page_problems();
    assert_eq!(
        (closed[0].key.as_str(), closed[0].problems.len()),
        (key.as_str(), 0)
    );
    rig.sync(&[video()]);
    rig.sync(&[]);
    assert!(
        rig.host.take_page_problems().is_empty(),
        "no problems, nothing cleared"
    );
}

#[test]
fn a_closed_view_forgets_its_payloads_and_readiness() {
    let mut rig = Rig::new();
    let page = video();
    rig.sync(std::slice::from_ref(&page));
    rig.post(&page, json!({"t": "ready"}));
    rig.host.drain();
    let why = |rig: &Rig| {
        let response =
            rig.host
                .server()
                .serve(&page, "GET", "polywright://pipe/deck%3Aclip/src/1", None);
        String::from_utf8_lossy(&response.body).into_owned()
    };
    assert_eq!(
        why(&rig),
        "media/a.mp4 doesn't exist",
        "kept, read from the project"
    );
    rig.sync(&[]);
    assert!(!rig.host.is_ready("deck:clip"));
    assert_eq!(why(&rig), "src #1 is no longer kept");
}

#[test]
fn live_sites_reload_their_stylesheets_or_the_page() {
    let mut rig = Rig::new();
    let live = site_page(Path::new("/p"), "site", true);
    let mut still = site_page(Path::new("/p"), "docs", false);
    still.key = "site:docs".to_owned();
    rig.sync(&[live, still, video()]);
    rig.take_log();
    rig.host
        .files_changed(&["site/css/app.CSS".to_owned(), "docs/a.css".to_owned()]);
    let log = rig.take_log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(
        log[0].starts_with("site:preview (()=>{") && log[0].contains("'1'"),
        "{log:?}"
    );
    rig.host
        .files_changed(&["site/css/app.css".to_owned(), "site/index.html".to_owned()]);
    assert_eq!(rig.take_log(), ["site:preview location.reload();"]);
    rig.host
        .files_changed(&["sites/x.html".to_owned(), "README.md".to_owned()]);
    assert!(rig.take_log().is_empty());
}
