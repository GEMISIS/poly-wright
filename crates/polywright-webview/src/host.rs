//! The webviews' lifecycle, frame by frame, behind the [`PanelView`] seam.
//!
//! Each frame the shell reports every web panel of the open project and
//! where the one showing is ([`WebFrame`]). The host makes a panel's webview
//! the first time it shows, moves it to its rectangle when that changes,
//! hides it when it stops showing (another page, or an overlay over it), and
//! closes it when the view goes or its page changes. A hidden webview keeps
//! its page, which pauses (the page gets `visibilitychange`).
//!
//! The pages' messages arrive through a [`Messenger`] the adapter's IPC
//! handlers post to. [`Host::drain`] reads them: only from the view's own
//! page, checked by [`crate::bridge`], answered at once when the host can
//! (the theme, a refusal), and otherwise handed to the shell as
//! [`PanelRequest`]s, whose [`PanelReply`]s come back through
//! [`Host::respond`].

use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::Value;

use crate::bridge::{self, ASK_EVERY, Checked, Message, PanelCall, Unreadable};
use crate::script::{init_script, theme_script};
use crate::{
    PanelReply, PanelRequest, PixelRect, Ready, Source, Theme, UrlStyle, WebFrame, WebPage,
};

/// One webview, as the host drives it. The binary's adapter implements it
/// with `wry`; tests record the calls.
pub trait PanelView {
    /// Move and size it, in the window's physical pixels.
    fn set_bounds(&self, bounds: PixelRect);
    /// Show or hide it.
    fn set_visible(&self, visible: bool);
    /// Run `script` in its page.
    fn evaluate(&self, script: &str);
    /// Give the keyboard back to the window.
    fn focus_parent(&self);
}

/// Where the pages' messages are posted from. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Messenger {
    /// The host's inbox.
    sender: Sender<Incoming>,
}

impl Messenger {
    /// Post `body`, which the page at `url` sent from the view `key`.
    pub fn post(&self, key: &str, url: &str, body: String) {
        let incoming = Incoming {
            key: key.to_owned(),
            url: url.to_owned(),
            body,
        };
        // The host is gone only once its webviews are, so nothing can post.
        let _ = self.sender.send(incoming);
    }
}

/// A message from a page.
#[derive(Debug)]
struct Incoming {
    /// The view whose webview it came from.
    key: String,
    /// The address of the page that sent it.
    url: String,
    /// What it said.
    body: String,
}

/// A webview the host made.
struct Live<V> {
    /// What it shows.
    page: WebPage,
    /// The webview.
    view: V,
    /// Where it shows, or `None` while it is hidden.
    shown: Option<PixelRect>,
}

/// The web panels' host.
pub struct Host<V> {
    /// How addresses are spelled.
    style: UrlStyle,
    /// Each view's webview, by instance key.
    views: BTreeMap<String, Live<V>>,
    /// Pages whose webview could not be made, not tried again while the
    /// view shows the same page.
    failed: BTreeMap<String, WebPage>,
    /// What the adapter posts to.
    messenger: Messenger,
    /// What it posted.
    inbox: Receiver<Incoming>,
    /// The theme pages were last given.
    theme: Theme,
    /// The view whose page has the keyboard, if one does.
    focused: Option<String>,
    /// When each view last asked the Project Agent, by egui's time.
    asked: BTreeMap<String, f64>,
    /// egui's time at the last frame.
    now: f64,
    /// Pages that said they are ready, since the last [`Host::take_ready`].
    ready: Vec<Ready>,
    /// Where each view's playback stands, as its page last said, since the
    /// last [`Host::take_media`].
    media: BTreeMap<String, Value>,
}

impl<V: PanelView> Host<V> {
    /// A host with no webviews, spelling addresses in `style`.
    pub fn new(style: UrlStyle) -> Self {
        let (sender, inbox) = mpsc::channel();
        Self {
            style,
            views: BTreeMap::new(),
            failed: BTreeMap::new(),
            messenger: Messenger { sender },
            inbox,
            theme: Theme::default(),
            focused: None,
            asked: BTreeMap::new(),
            now: 0.0,
            ready: Vec::new(),
            media: BTreeMap::new(),
        }
    }

    /// Where the adapter's IPC handlers post the pages' messages.
    pub fn messenger(&self) -> Messenger {
        self.messenger.clone()
    }

    /// The views with a webview, by instance key.
    pub fn views(&self) -> Vec<&str> {
        self.views.keys().map(String::as_str).collect()
    }

    /// The view whose page has the keyboard, if one does.
    pub fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    /// Bring the webviews in line with `frame`, making the ones that show
    /// for the first time with `create`, which gets the page and the script
    /// to run before it. Returns each view whose webview could not be made,
    /// by instance key, with why.
    pub fn sync(
        &mut self,
        frame: &WebFrame,
        create: &mut dyn FnMut(&WebPage, String) -> Result<V, String>,
    ) -> Vec<(String, String)> {
        self.now = frame.now;
        let theme_changed = frame.theme != self.theme;
        self.theme = frame.theme.clone();
        let current = |page: &WebPage| frame.surfaces.iter().any(|s| &s.page == page);
        self.views.retain(|_, live| current(&live.page));
        self.failed.retain(|_, page| current(page));
        if self
            .focused
            .as_ref()
            .is_some_and(|panel| !self.views.contains_key(panel))
        {
            self.focused = None;
        }
        let mut failures = Vec::new();
        for surface in &frame.surfaces {
            let panel = &surface.page.key;
            if let Some(live) = self.views.get_mut(panel) {
                if theme_changed {
                    live.view.evaluate(&theme_script(&self.theme));
                }
                place(live, surface.bounds);
                if live.shown.is_none() && self.focused.as_ref() == Some(panel) {
                    live.view.focus_parent();
                    self.focused = None;
                }
                continue;
            }
            let Some(bounds) = surface.bounds else {
                continue;
            };
            if self.failed.contains_key(panel) {
                continue;
            }
            match create(&surface.page, init_script(&self.theme, self.style)) {
                Ok(view) => {
                    let mut live = Live {
                        page: surface.page.clone(),
                        view,
                        shown: None,
                    };
                    place(&mut live, Some(bounds));
                    self.views.insert(panel.clone(), live);
                }
                Err(why) => {
                    self.failed.insert(panel.clone(), surface.page.clone());
                    failures.push((panel.clone(), why));
                }
            }
        }
        if frame.pressed_outside
            && let Some(panel) = self.focused.take()
            && let Some(live) = self.views.get(&panel)
        {
            live.view.focus_parent();
        }
        failures
    }

    /// Read what the pages posted: the requests for the shell to carry out,
    /// each already checked. Refusals and the theme are answered here.
    pub fn drain(&mut self) -> Vec<PanelRequest> {
        let mut requests = Vec::new();
        let incoming: Vec<Incoming> = self.inbox.try_iter().collect();
        for message in incoming {
            let Some(page) = self.views.get(&message.key).map(|live| live.page.clone()) else {
                continue;
            };
            if !self.style.is_own(&message.url, &page) {
                continue;
            }
            let answer = match bridge::parse(&message.body) {
                Ok(Message::Event { name, detail }) => {
                    self.event(&message.key, &name, detail);
                    None
                }
                Ok(Message::Call { id, method, params }) => {
                    match bridge::check(&page, &method, &params) {
                        Ok(Checked::Theme) => Some((id, Ok(self.theme.to_json()))),
                        Ok(Checked::Forward(call)) => match self.allow(&message.key, &call) {
                            Ok(()) => {
                                requests.push(PanelRequest {
                                    key: message.key.clone(),
                                    panel: page.panel.clone(),
                                    folder: match &page.source {
                                        Source::Panel { folder, .. } => Some(folder.clone()),
                                        Source::Builtin { .. } => None,
                                    },
                                    id,
                                    call,
                                });
                                None
                            }
                            Err(why) => Some((id, Err(why))),
                        },
                        Err(why) => Some((id, Err(why))),
                    }
                }
                Err(Unreadable { id, why }) => id.map(|id| (id, Err(why))),
            };
            if let Some((id, result)) = answer {
                self.respond(&PanelReply {
                    key: message.key,
                    id,
                    result,
                });
            }
        }
        requests
    }

    /// Hand `reply` to its page, if the view still has one.
    pub fn respond(&mut self, reply: &PanelReply) {
        self.tell(&reply.key, &reply.script());
    }

    /// Run `script` in the view `key`'s page, if it still has one.
    fn tell(&self, key: &str, script: &str) {
        if let Some(live) = self.views.get(key) {
            live.view.evaluate(script);
        }
    }

    /// The pages that said they are ready since the last call.
    pub fn take_ready(&mut self) -> Vec<Ready> {
        std::mem::take(&mut self.ready)
    }

    /// Where each view's playback stands, by instance key, as its page last
    /// said since the last call.
    pub fn take_media(&mut self) -> BTreeMap<String, Value> {
        std::mem::take(&mut self.media)
    }

    /// Tell the view `key`'s page to change its playback to `state`, such
    /// as `{"time": 4.5, "playing": true}`.
    pub fn control(&self, key: &str, state: &Value) {
        let script =
            format!("window.__polywright_host&&window.__polywright_host.control({state});");
        self.tell(key, &script);
    }

    /// Something happened in the view `key`'s page.
    fn event(&mut self, key: &str, name: &str, detail: Value) {
        match name {
            "hello" => self.tell(key, &theme_script(&self.theme)),
            "focus" => self.focused = Some(key.to_owned()),
            "blur" if self.focused.as_deref() == Some(key) => self.focused = None,
            "ready" => self.ready.push(Ready {
                key: key.to_owned(),
                detail,
            }),
            "media" if detail.is_object() => {
                self.media.insert(key.to_owned(), detail);
            }
            _ => {}
        }
    }

    /// Whether the view `key` may make `call` now: a question at most
    /// every [`ASK_EVERY`] seconds.
    fn allow(&mut self, key: &str, call: &PanelCall) -> Result<(), String> {
        if !matches!(call, PanelCall::Ask(_)) {
            return Ok(());
        }
        if let Some(last) = self.asked.get(key)
            && self.now - last < ASK_EVERY
        {
            return Err("ask was called again too soon; wait a moment".to_owned());
        }
        self.asked.insert(key.to_owned(), self.now);
        Ok(())
    }
}

/// Show `live` at `bounds`, or hide it for `None`, telling the webview only
/// what changed. A webview is moved before it is shown, so it never flashes
/// where it was.
fn place<V: PanelView>(live: &mut Live<V>, bounds: Option<PixelRect>) {
    match (bounds, live.shown) {
        (Some(bounds), shown) if shown != Some(bounds) => {
            live.view.set_bounds(bounds);
            if shown.is_none() {
                live.view.set_visible(true);
            }
            live.shown = Some(bounds);
        }
        (None, Some(_)) => {
            live.view.set_visible(false);
            live.shown = None;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
