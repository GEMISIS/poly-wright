//! The lifecycle with a recording [`PanelView`]: what each webview is told,
//! frame by frame.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use super::*;
use crate::script::theme_script;
use crate::tests::{builtin_page, panel_page};

/// What every fake webview was told, in order, as `<key> <call>`.
type Log = Rc<RefCell<Vec<String>>>;

/// A webview that writes what it is told to the log; with `parks`, it
/// parks its own way (as an adapter may), else by the default.
struct Recorder {
    key: String,
    log: Log,
    parks: bool,
}

impl Recorder {
    fn note(&self, what: String) {
        self.log.borrow_mut().push(format!("{} {what}", self.key));
    }
}

impl PanelView for Recorder {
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

    fn park(&self, bounds: PixelRect) {
        match self.parks {
            true => self.note(format!("park {}x{}", bounds.width, bounds.height)),
            false => self.set_bounds(PixelRect {
                x: PARK_AT,
                y: PARK_AT,
                ..bounds
            }),
        }
    }
}

/// A webview with only the required calls, parking by default.
struct Plain(Log);

impl PanelView for Plain {
    fn set_bounds(&self, bounds: PixelRect) {
        self.0
            .borrow_mut()
            .push(format!("bounds {},{}", bounds.x, bounds.y));
    }
    fn set_visible(&self, _: bool) {}
    fn evaluate(&self, _: &str) {}
    fn focus_parent(&self) {}
}

/// Views with a log of what their webviews were told.
struct Rig {
    views: Views<Recorder>,
    log: Log,
    made: Vec<String>,
    refuse: bool,
}

impl Rig {
    fn new() -> Self {
        Self {
            views: Views::new(theme_script),
            log: Log::default(),
            made: Vec::new(),
            refuse: false,
        }
    }

    fn sync(&mut self, frame: &Frame) -> Synced {
        let log = Rc::clone(&self.log);
        let made = &mut self.made;
        let refuse = self.refuse;
        self.views.sync(frame, &mut |page, _theme| {
            made.push(page.key.clone());
            match refuse {
                true => Err("no webview here".to_owned()),
                false => Ok(Recorder {
                    key: page.key.clone(),
                    log: Rc::clone(&log),
                    parks: true,
                }),
            }
        })
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.borrow_mut())
    }
}

fn page() -> WebPage {
    panel_page(Path::new("/p"), &[], &[])
}

fn model() -> WebPage {
    builtin_page(Path::new("/p"), "model:robot", "model3d")
}

fn at(x: i32) -> PixelRect {
    sized(x, 300)
}

fn sized(x: i32, width: u32) -> PixelRect {
    PixelRect {
        x,
        y: 20,
        width,
        height: 200,
    }
}

fn frame(now: f64, surfaces: Vec<(WebPage, Placement)>) -> Frame {
    Frame {
        surfaces: surfaces
            .into_iter()
            .map(|(page, placement)| Surface { page, placement })
            .collect(),
        theme: Theme::default(),
        pressed_outside: false,
        now,
    }
}

fn show(x: i32) -> Placement {
    Placement::Show(at(x))
}

#[test]
fn a_view_is_made_when_it_first_shows_moved_then_shown() {
    let mut rig = Rig::new();
    let synced = rig.sync(&frame(1.0, vec![(page(), Placement::Park)]));
    assert_eq!(synced, Synced::default());
    assert!(rig.made.is_empty(), "nothing made until it shows");
    let synced = rig.sync(&frame(1.0, vec![(page(), show(10)), (model(), show(400))]));
    assert_eq!(synced.created, ["model:map", "model:robot"]);
    assert_eq!(rig.views.keys(), ["model:map", "model:robot"]);
    assert_eq!(
        rig.take_log(),
        [
            "model:map bounds 10,20 300x200",
            "model:map visible true",
            "model:robot bounds 400,20 300x200",
            "model:robot visible true",
        ]
    );
    rig.sync(&frame(1.1, vec![(page(), show(10)), (model(), show(400))]));
    assert!(rig.take_log().is_empty(), "nothing changed, nothing said");
    assert_eq!(rig.views.page("model:map"), Some(&page()));
    assert_eq!(rig.views.pages().len(), 2);
}

#[test]
fn a_covered_view_is_parked_and_comes_back_without_being_hidden() {
    let mut rig = Rig::new();
    rig.sync(&frame(1.0, vec![(page(), show(10))]));
    rig.take_log();
    rig.sync(&frame(1.1, vec![(page(), Placement::Park)]));
    assert_eq!(rig.take_log(), ["model:map park 300x200"]);
    rig.sync(&frame(1.2, vec![(page(), Placement::Park)]));
    assert!(rig.take_log().is_empty(), "parked once");
    rig.sync(&frame(1.3, vec![(page(), show(10))]));
    assert_eq!(
        rig.take_log(),
        ["model:map bounds 10,20 300x200"],
        "a move, no show"
    );
    // Coming back at another size is one move with the new size.
    rig.sync(&frame(1.31, vec![(page(), Placement::Park)]));
    rig.sync(&frame(
        1.32,
        vec![(page(), Placement::Show(sized(10, 500)))],
    ));
    assert_eq!(
        rig.take_log(),
        ["model:map park 300x200", "model:map bounds 10,20 500x200"]
    );
    let stats = rig.views.stats();
    assert_eq!(stats.hides_per_s, 0.0);
    assert_eq!(stats.parks_per_s, 2.0);
    assert_eq!(stats.totals, [0, 2, 1, 2, 1, 1]);
}

#[test]
fn only_a_page_no_longer_shown_is_hidden() {
    let mut rig = Rig::new();
    rig.sync(&frame(1.0, vec![(page(), show(10))]));
    rig.take_log();
    rig.sync(&frame(1.1, vec![(page(), Placement::Hide)]));
    assert_eq!(rig.take_log(), ["model:map visible false"]);
    rig.sync(&frame(1.2, vec![(page(), Placement::Hide)]));
    rig.sync(&frame(1.3, vec![(page(), Placement::Park)]));
    assert!(
        rig.take_log().is_empty(),
        "a hidden view stays hidden until it shows"
    );
    rig.sync(&frame(1.4, vec![(page(), show(10))]));
    assert_eq!(
        rig.take_log(),
        ["model:map bounds 10,20 300x200", "model:map visible true"]
    );
    // A parked view can be hidden too.
    rig.sync(&frame(1.5, vec![(page(), Placement::Park)]));
    rig.sync(&frame(1.6, vec![(page(), Placement::Hide)]));
    assert_eq!(
        rig.take_log(),
        ["model:map park 300x200", "model:map visible false"]
    );
    assert_eq!(rig.views.stats().hides_per_s, 2.0);
}

#[test]
fn moves_are_immediate_and_sizes_are_coalesced() {
    let mut rig = Rig::new();
    rig.sync(&frame(1.0, vec![(page(), show(10))]));
    rig.take_log();
    // A move keeps up with every frame.
    rig.sync(&frame(1.01, vec![(page(), show(12))]));
    assert_eq!(rig.take_log(), ["model:map bounds 12,20 300x200"]);
    // A new size this soon waits, but its position doesn't.
    rig.sync(&frame(
        1.02,
        vec![(page(), Placement::Show(sized(14, 310)))],
    ));
    assert_eq!(rig.take_log(), ["model:map bounds 14,20 300x200"]);
    let wake = rig.views.next_wake().expect("a size is due");
    assert!((wake - 0.08).abs() < 1e-9, "{wake}");
    rig.sync(&frame(
        1.05,
        vec![(page(), Placement::Show(sized(14, 320)))],
    ));
    assert!(rig.take_log().is_empty(), "still too soon, same place");
    // Once the size may change, the latest one is applied.
    rig.sync(&frame(1.1, vec![(page(), Placement::Show(sized(14, 330)))]));
    assert_eq!(rig.take_log(), ["model:map bounds 14,20 330x200"]);
    assert_eq!(rig.views.next_wake(), None);
    // A held size given up (back to the current one) is dropped.
    rig.sync(&frame(
        1.15,
        vec![(page(), Placement::Show(sized(14, 340)))],
    ));
    rig.sync(&frame(
        1.16,
        vec![(page(), Placement::Show(sized(14, 330)))],
    ));
    assert!(rig.take_log().is_empty());
    assert_eq!(rig.views.next_wake(), None);
    // An overdue size is due now.
    rig.sync(&frame(
        1.17,
        vec![(page(), Placement::Show(sized(14, 350)))],
    ));
    let mut late = frame(5.0, vec![(page(), Placement::Show(sized(14, 350)))]);
    late.surfaces.clear();
    rig.views.now = 5.0;
    assert_eq!(rig.views.next_wake(), Some(0.0));
    rig.sync(&late);
    assert_eq!(rig.views.keys(), Vec::<&str>::new());
    assert_eq!(rig.views.stats().resizes_per_s, 0.0);
}

#[test]
fn a_view_left_out_or_with_a_new_page_is_closed() {
    let mut rig = Rig::new();
    rig.sync(&frame(1.0, vec![(page(), show(0)), (model(), show(1))]));
    let synced = rig.sync(&frame(1.0, vec![(page(), show(0))]));
    assert_eq!(synced.closed, ["model:robot"]);
    assert_eq!(rig.views.keys(), ["model:map"]);
    let mut changed = page();
    changed.network = vec!["https://a.org".to_owned()];
    rig.made.clear();
    let synced = rig.sync(&frame(1.0, vec![(changed, show(0))]));
    assert_eq!(
        (synced.closed, synced.created),
        (vec!["model:map".to_owned()], vec!["model:map".to_owned()])
    );
    assert_eq!(rig.made.len(), 1, "made again for its new page");
}

#[test]
fn a_view_that_cannot_be_made_is_not_tried_again_for_the_same_page() {
    let mut rig = Rig::new();
    rig.refuse = true;
    let synced = rig.sync(&frame(1.0, vec![(page(), show(0))]));
    assert_eq!(
        synced.failures,
        [("model:map".to_owned(), "no webview here".to_owned())]
    );
    assert!(
        rig.sync(&frame(1.0, vec![(page(), show(0))]))
            .failures
            .is_empty()
    );
    assert_eq!(rig.made.len(), 1);
    rig.sync(&frame(1.0, Vec::new()));
    rig.refuse = false;
    rig.sync(&frame(1.0, vec![(page(), show(0))]));
    assert_eq!(rig.views.keys(), ["model:map"], "tried again once it went");
}

#[test]
fn a_new_theme_reaches_every_page() {
    let mut rig = Rig::new();
    rig.sync(&frame(
        1.0,
        vec![(page(), show(0)), (model(), Placement::Park)],
    ));
    rig.take_log();
    let mut darker = frame(1.0, vec![(page(), show(0)), (model(), Placement::Park)]);
    darker.theme = Theme {
        dark: true,
        vars: Vec::new(),
    };
    rig.sync(&darker);
    assert_eq!(
        rig.take_log(),
        [
            r#"model:map eval window.__pipeui_host&&window.__pipeui_host.theme({"dark":true,"vars":{}});"#
        ]
    );
    assert!(rig.views.theme().dark);
    rig.views.evaluate("model:map", "1");
    rig.views.evaluate("gone", "2");
    assert_eq!(rig.take_log(), ["model:map eval 1"]);
}

#[test]
fn the_keyboard_comes_back_on_a_press_outside_or_when_the_view_goes_away() {
    let mut rig = Rig::new();
    rig.sync(&frame(1.0, vec![(page(), show(0)), (model(), show(1))]));
    rig.views.focus("model:robot");
    rig.take_log();
    let mut pressed = frame(1.0, vec![(page(), show(0)), (model(), show(1))]);
    pressed.pressed_outside = true;
    rig.sync(&pressed);
    assert_eq!(rig.take_log(), ["model:robot focus parent"]);
    assert_eq!(rig.views.focused(), None);
    rig.sync(&pressed);
    assert!(rig.take_log().is_empty(), "nothing has the keyboard now");
    rig.views.focus("model:robot");
    rig.views.blur("model:map");
    assert_eq!(
        rig.views.focused(),
        Some("model:robot"),
        "another view's blur"
    );
    rig.sync(&frame(
        1.0,
        vec![(page(), show(0)), (model(), Placement::Park)],
    ));
    assert_eq!(
        rig.take_log(),
        ["model:robot park 300x200", "model:robot focus parent"]
    );
    rig.views.focus("model:map");
    rig.views.blur("model:map");
    assert_eq!(rig.views.focused(), None);
    rig.views.focus("model:map");
    rig.sync(&frame(1.0, vec![(model(), show(1))]));
    assert_eq!(rig.views.focused(), None, "its view went");
    // A press outside with a focused view whose webview is gone does nothing.
    rig.views.focus("gone");
    let mut pressed = frame(1.0, vec![(model(), show(1))]);
    pressed.pressed_outside = true;
    rig.views.focused = Some("model:none".to_owned());
    rig.sync(&pressed);
    assert_eq!(rig.views.focused(), None);
}

#[test]
fn by_default_a_view_is_parked_far_off_at_its_size() {
    let log = Log::default();
    let view = Plain(Rc::clone(&log));
    view.park(at(5));
    assert_eq!(log.borrow().as_slice(), ["bounds -100000,-100000"]);
    let recorder = Recorder {
        key: "k".to_owned(),
        log: Log::default(),
        parks: false,
    };
    recorder.park(at(5));
    assert_eq!(
        recorder.log.borrow().as_slice(),
        ["k bounds -100000,-100000 300x200"]
    );
    view.set_visible(true);
    view.evaluate("x");
    view.focus_parent();
}
