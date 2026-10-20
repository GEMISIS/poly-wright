use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::json;

use super::*;
use crate::tests::panel_page;
use crate::{PixelRect, Placement, Theme, WebSurface};

/// What every fake webview was told, in order, as `<key> <call>`.
type Log = Rc<RefCell<Vec<String>>>;

/// A webview that writes what it is told to the log.
struct Fake {
    key: String,
    log: Log,
}

impl PanelView for Fake {
    fn set_bounds(&self, bounds: PixelRect) {
        let PixelRect {
            x,
            y,
            width,
            height,
        } = bounds;
        self.note(format!("bounds {x},{y} {width}x{height}"));
    }

    fn set_visible(&self, visible: bool) {
        self.note(format!("visible {visible}"));
    }

    fn evaluate(&self, script: &str) {
        self.note(format!("eval {script}"));
    }

    fn focus_parent(&self) {
        self.note("focus parent".to_owned());
    }
}

impl Fake {
    fn note(&self, what: String) {
        self.log.borrow_mut().push(format!("{} {what}", self.key));
    }
}

/// A host with a log of what its webviews were told, and of what it was
/// asked to make.
struct Rig {
    host: Host<Fake>,
    log: Log,
    made: Vec<(String, String)>,
    refuse: bool,
}

impl Rig {
    fn new() -> Self {
        Self {
            host: Host::new(UrlStyle::Custom),
            log: Log::default(),
            made: Vec::new(),
            refuse: false,
        }
    }

    fn sync(&mut self, frame: &WebFrame) -> Vec<(String, String)> {
        let log = Rc::clone(&self.log);
        let made = &mut self.made;
        let refuse = self.refuse;
        self.host.sync(frame, &mut |page, script| {
            made.push((page.key.clone(), script));
            match refuse {
                true => Err("no webview here".to_owned()),
                false => Ok(Fake {
                    key: page.key.clone(),
                    log: Rc::clone(&log),
                }),
            }
        })
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.borrow_mut())
    }

    fn post(&self, page: &WebPage, body: Value) {
        let url = UrlStyle::Custom.page_url(page);
        self.host
            .messenger()
            .post(&page.key, &url, body.to_string());
    }
}

fn page() -> WebPage {
    panel_page(Path::new("/p"), &["docs/parts.md"], &[])
}

fn model() -> WebPage {
    WebPage::model_3d("model", "robot", PathBuf::from("/p"), "a.glb", true)
}

fn at(x: i32) -> PixelRect {
    PixelRect {
        x,
        y: 20,
        width: 300,
        height: 200,
    }
}

fn frame(surfaces: Vec<(WebPage, Option<PixelRect>)>) -> WebFrame {
    WebFrame {
        surfaces: surfaces
            .into_iter()
            .map(|(page, bounds)| WebSurface {
                page,
                placement: bounds.map_or(Placement::Hide, Placement::Show),
            })
            .collect(),
        theme: Theme {
            dark: false,
            vars: vec![("--pw-base".to_owned(), "#fff".to_owned())],
        },
        pressed_outside: false,
        now: 10.0,
    }
}

fn dark() -> Theme {
    Theme {
        dark: true,
        vars: vec![("--pw-base".to_owned(), "#000".to_owned())],
    }
}

#[test]
fn a_view_is_made_when_it_first_shows_moved_then_shown() {
    let mut rig = Rig::new();
    assert!(rig.sync(&frame(vec![(page(), None)])).is_empty());
    assert!(rig.made.is_empty(), "nothing made until it shows");
    rig.sync(&frame(vec![
        (page(), Some(at(10))),
        (model(), Some(at(400))),
    ]));
    assert_eq!(rig.host.views(), ["model:map", "model:robot"]);
    let (key, script) = &rig.made[0];
    assert_eq!(key, "model:map");
    assert!(script.contains(r##"let theme = {"dark":false,"vars":{"--pw-base":"#fff"}};"##));
    assert_eq!(
        rig.take_log(),
        [
            "model:map bounds 10,20 300x200",
            "model:map visible true",
            "model:robot bounds 400,20 300x200",
            "model:robot visible true",
        ]
    );
    rig.sync(&frame(vec![
        (page(), Some(at(10))),
        (model(), Some(at(400))),
    ]));
    assert!(rig.take_log().is_empty(), "nothing changed, nothing said");
    rig.sync(&frame(vec![(page(), Some(at(12))), (model(), None)]));
    assert_eq!(
        rig.take_log(),
        [
            "model:map bounds 12,20 300x200",
            "model:robot visible false"
        ]
    );
    rig.sync(&frame(vec![
        (page(), Some(at(12))),
        (model(), Some(at(400))),
    ]));
    assert_eq!(
        rig.take_log(),
        [
            "model:robot bounds 400,20 300x200",
            "model:robot visible true"
        ]
    );
}

#[test]
fn a_view_left_out_or_with_a_new_page_is_closed() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(page(), Some(at(0))), (model(), Some(at(1)))]));
    rig.sync(&frame(vec![(page(), Some(at(0)))]));
    assert_eq!(rig.host.views(), ["model:map"]);
    let mut changed = page();
    changed.network = vec!["https://a.org".to_owned()];
    rig.made.clear();
    rig.sync(&frame(vec![(changed, Some(at(0)))]));
    assert_eq!(rig.made.len(), 1, "made again for its new page");
}

#[test]
fn a_view_that_cannot_be_made_is_not_tried_again_for_the_same_page() {
    let mut rig = Rig::new();
    rig.refuse = true;
    let failures = rig.sync(&frame(vec![(page(), Some(at(0)))]));
    assert_eq!(
        failures,
        [("model:map".to_owned(), "no webview here".to_owned())]
    );
    assert!(rig.sync(&frame(vec![(page(), Some(at(0)))])).is_empty());
    assert_eq!(rig.made.len(), 1);
    rig.sync(&frame(Vec::new()));
    rig.refuse = false;
    rig.sync(&frame(vec![(page(), Some(at(0)))]));
    assert_eq!(rig.host.views(), ["model:map"], "tried again once it went");
}

#[test]
fn a_new_theme_reaches_every_page() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(page(), Some(at(0))), (model(), None)]));
    rig.take_log();
    let mut darker = frame(vec![(page(), Some(at(0))), (model(), None)]);
    darker.theme = dark();
    rig.sync(&darker);
    assert_eq!(
        rig.take_log(),
        [
            r##"model:map eval window.__polywright_host&&window.__polywright_host.theme({"dark":true,"vars":{"--pw-base":"#000"}});"##
        ]
    );
}

#[test]
fn requests_from_the_page_are_checked_then_forwarded() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(page(), Some(at(0))), (model(), Some(at(1)))]));
    rig.take_log();
    rig.post(
        &page(),
        json!({"id": 1, "method": "readFile", "params": {"path": "docs/parts.md"}}),
    );
    rig.post(
        &model(),
        json!({"id": 2, "method": "select", "params": {"part": "arm"}}),
    );
    let requests = rig.host.drain();
    assert_eq!(
        requests,
        [
            PanelRequest {
                key: "model:map".to_owned(),
                panel: "model".to_owned(),
                folder: Some(".polywright/panels/model".to_owned()),
                id: 1,
                call: PanelCall::ReadFile("docs/parts.md".to_owned()),
            },
            PanelRequest {
                key: "model:robot".to_owned(),
                panel: "model".to_owned(),
                folder: None,
                id: 2,
                call: PanelCall::Select(Some("arm".to_owned())),
            },
        ]
    );
    rig.host.respond(&requests[0].reply(Ok(json!("# Parts"))));
    rig.host.respond(&PanelReply {
        key: "model:gone".to_owned(),
        id: 9,
        result: Ok(Value::Null),
    });
    assert_eq!(
        rig.take_log(),
        [
            r##"model:map eval window.__polywright_host&&window.__polywright_host.resolve({"id":1,"ok":true,"value":"# Parts"});"##
        ]
    );
}

#[test]
fn refusals_and_the_theme_are_answered_by_the_host() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(page(), Some(at(0)))]));
    rig.take_log();
    rig.post(&page(), json!({"id": 1, "method": "theme"}));
    rig.post(
        &page(),
        json!({"id": 2, "method": "readFile", "params": {"path": ".git/config"}}),
    );
    rig.post(&page(), json!({"id": 3}));
    rig.post(&page(), json!("not a call"));
    rig.host.messenger().post(
        "model:map",
        "polywright://panel/model/index.html",
        "{nope".to_owned(),
    );
    assert!(rig.host.drain().is_empty());
    let log = rig.take_log();
    assert_eq!(log.len(), 3, "{log:?}");
    assert!(log[0].contains(
        r##"resolve({"id":1,"ok":true,"value":{"dark":false,"vars":{"--pw-base":"#fff"}}})"##
    ));
    assert!(
        log[1].contains(r#""id":2,"ok":false"#)
            && log[1].contains("declares in capabilities.files")
    );
    assert!(log[2].contains(r#"{"error":"a call has no \"method\"","id":3,"ok":false}"#));
}

#[test]
fn messages_from_elsewhere_or_closed_views_are_dropped() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(page(), Some(at(0)))]));
    rig.take_log();
    let call = json!({"id": 1, "method": "data"}).to_string();
    let messenger = rig.host.messenger();
    messenger.post("model:map", "https://evil.example/", call.clone());
    messenger.post(
        "model:map",
        "polywright://panel/other/index.html",
        call.clone(),
    );
    messenger.post("model:gone", "polywright://panel/model/index.html", call);
    assert!(rig.host.drain().is_empty());
    assert!(rig.take_log().is_empty());
}

#[test]
fn questions_are_spaced_out() {
    let mut rig = Rig::new();
    let ask = |id: u64| json!({"id": id, "method": "ask", "params": {"text": "Why?"}});
    rig.sync(&frame(vec![(page(), Some(at(0)))]));
    rig.take_log();
    rig.post(&page(), ask(1));
    rig.post(&page(), ask(2));
    let asked = rig.host.drain();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].call, PanelCall::Ask("Why?".to_owned()));
    assert!(rig.take_log()[0].contains("ask was called again too soon"));
    let mut later = frame(vec![(page(), Some(at(0)))]);
    later.now = 10.0 + ASK_EVERY;
    rig.sync(&later);
    rig.post(&page(), ask(3));
    assert_eq!(rig.host.drain().len(), 1);
}

#[test]
fn page_events_track_focus_readiness_and_the_theme() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(page(), Some(at(0))), (model(), Some(at(1)))]));
    rig.take_log();
    rig.post(&page(), json!({"event": "hello"}));
    rig.post(&model(), json!({"event": "focus"}));
    rig.post(
        &model(),
        json!({"event": "ready", "detail": {"renderer": "webgl2", "frames": 3}}),
    );
    rig.post(&model(), json!({"event": "scrolled"}));
    assert!(rig.host.drain().is_empty());
    assert_eq!(rig.host.focused(), Some("model:robot"));
    assert_eq!(
        rig.host.take_ready(),
        [Ready {
            key: "model:robot".to_owned(),
            detail: json!({"renderer": "webgl2", "frames": 3}),
        }]
    );
    assert!(rig.host.take_ready().is_empty());
    assert_eq!(rig.take_log().len(), 1, "hello gets the theme");
    rig.post(&page(), json!({"event": "blur"}));
    rig.host.drain();
    assert_eq!(
        rig.host.focused(),
        Some("model:robot"),
        "another view's blur"
    );
    rig.post(&model(), json!({"event": "blur"}));
    rig.host.drain();
    assert_eq!(rig.host.focused(), None);
}

#[test]
fn the_keyboard_comes_back_on_a_press_outside_or_when_the_view_hides() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(page(), Some(at(0))), (model(), Some(at(1)))]));
    rig.post(&model(), json!({"event": "focus"}));
    rig.host.drain();
    rig.take_log();
    let mut pressed = frame(vec![(page(), Some(at(0))), (model(), Some(at(1)))]);
    pressed.pressed_outside = true;
    rig.sync(&pressed);
    assert_eq!(rig.take_log(), ["model:robot focus parent"]);
    assert_eq!(rig.host.focused(), None);
    rig.sync(&pressed);
    assert!(rig.take_log().is_empty(), "nothing has the keyboard now");
    rig.post(&model(), json!({"event": "focus"}));
    rig.host.drain();
    rig.sync(&frame(vec![(page(), Some(at(0))), (model(), None)]));
    assert_eq!(
        rig.take_log(),
        ["model:robot visible false", "model:robot focus parent"]
    );
    rig.post(&page(), json!({"event": "focus"}));
    rig.host.drain();
    rig.sync(&frame(vec![(model(), None)]));
    assert_eq!(rig.host.focused(), None, "its view closed");
    rig.post(&model(), json!({"event": "focus"}));
    rig.host.drain();
    rig.sync(&frame(Vec::new()));
    rig.sync(&pressed);
    assert_eq!(rig.host.focused(), None);
}

#[test]
fn a_player_says_where_playback_stands_and_is_told_to_change_it() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(model(), Some(at(0)))]));
    rig.take_log();
    rig.post(
        &model(),
        json!({"event": "media", "detail": {"time": 1.0, "playing": true}}),
    );
    rig.post(
        &model(),
        json!({"event": "media", "detail": {"time": 1.25, "playing": true}}),
    );
    // Not an object: not news.
    rig.post(&model(), json!({"event": "media", "detail": 3}));
    assert!(rig.host.drain().is_empty());
    let media = rig.host.take_media();
    assert_eq!(
        media,
        BTreeMap::from([(
            "model:robot".to_owned(),
            json!({"time": 1.25, "playing": true})
        )])
    );
    assert!(rig.host.take_media().is_empty());
    rig.host.control("model:robot", &json!({"time": 4.5}));
    rig.host.control("gone:view", &json!({"time": 1}));
    assert_eq!(
        rig.take_log(),
        [
            "model:robot eval window.__polywright_host&&window.__polywright_host.control({\"time\":4.5});"
        ]
    );
}

#[test]
fn size_changes_are_coalesced_and_counted() {
    let mut rig = Rig::new();
    rig.sync(&frame(vec![(page(), Some(at(0)))]));
    rig.take_log();
    let mut bigger = frame(vec![(
        page(),
        Some(PixelRect {
            width: 500,
            ..at(0)
        }),
    )]);
    bigger.now = 10.05;
    rig.sync(&bigger);
    assert!(rig.take_log().is_empty(), "too soon to resize");
    let wake = rig.host.next_wake().expect("a resize is due");
    assert!((wake - 0.05).abs() < 1e-9, "{wake}");
    bigger.now = 10.2;
    rig.sync(&bigger);
    assert_eq!(rig.take_log(), ["model:map bounds 0,20 500x200"]);
    assert_eq!(rig.host.next_wake(), None);
    let stats = rig.host.stats();
    assert_eq!(
        (stats.views, stats.showing, stats.resizes_per_s),
        (1, 1, 1.0)
    );
}
