//! A2UI's web host: [`pipeui_web::Views`] for the webviews' lifecycle (so
//! size changes are coalesced and counted, as for pipeui), plus
//! `window.polywright`'s messages.
//!
//! Each frame the shell reports every web panel of the open project and
//! where the one showing is ([`WebFrame`]); a view with no bounds is
//! hidden, as before. The pages' messages arrive through a [`Messenger`]
//! the adapter's IPC handlers post to. [`Host::drain`] reads them: only
//! from the view's own page, checked by [`crate::bridge`], answered at once
//! when the host can (the theme, a refusal), and otherwise handed to the
//! shell as [`PanelRequest`]s, whose [`PanelReply`]s come back through
//! [`Host::respond`].

use std::collections::BTreeMap;

use pipeui_web::inbox::Inbox;
use pipeui_web::views::{Frame, Placement, Surface, Views};
use pipeui_web::{Messenger, PanelView, WebStats};
use serde_json::Value;

use crate::bridge::{self, ASK_EVERY, Checked, Message, PanelCall, Unreadable};
use crate::script::{init_script, theme_script};
use crate::{PanelReply, PanelRequest, Ready, Source, UrlStyle, WebFrame, WebPage};

/// The web panels' host.
pub struct Host<V> {
    /// How addresses are spelled.
    style: UrlStyle,
    /// The webviews.
    views: Views<V>,
    /// Each view's page in the last frame, by instance key.
    pages: BTreeMap<String, WebPage>,
    /// What the adapter posts to.
    inbox: Inbox,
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
        Self {
            style,
            views: Views::new(theme_script),
            pages: BTreeMap::new(),
            inbox: Inbox::new(),
            asked: BTreeMap::new(),
            now: 0.0,
            ready: Vec::new(),
            media: BTreeMap::new(),
        }
    }

    /// Where the adapter's IPC handlers post the pages' messages.
    pub fn messenger(&self) -> Messenger {
        self.inbox.messenger()
    }

    /// The views with a webview, by instance key.
    pub fn views(&self) -> Vec<&str> {
        self.views.keys()
    }

    /// The view whose page has the keyboard, if one does.
    pub fn focused(&self) -> Option<&str> {
        self.views.focused()
    }

    /// The webviews' counts, for the debug window.
    pub fn stats(&self) -> WebStats {
        self.views.stats()
    }

    /// In how many seconds the host needs another sync, if it does.
    pub fn next_wake(&self) -> Option<f64> {
        self.views.next_wake()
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
        self.pages = frame
            .surfaces
            .iter()
            .map(|surface| (surface.page.key.clone(), surface.page.clone()))
            .collect();
        let web = Frame {
            surfaces: frame
                .surfaces
                .iter()
                .map(|surface| Surface {
                    page: surface.page.to_web(),
                    placement: surface.bounds.map_or(Placement::Hide, Placement::Show),
                })
                .collect(),
            theme: frame.theme.clone(),
            pressed_outside: frame.pressed_outside,
            now: frame.now,
        };
        let (style, pages) = (self.style, &self.pages);
        self.views
            .sync(&web, &mut |page, theme| {
                create(&pages[&page.key], init_script(theme, style))
            })
            .failures
    }

    /// Read what the pages posted: the requests for the shell to carry out,
    /// each already checked. Refusals and the theme are answered here.
    pub fn drain(&mut self) -> Vec<PanelRequest> {
        let mut requests = Vec::new();
        for message in self.inbox.take() {
            let Some(web) = self.views.page(&message.key) else {
                continue;
            };
            if !self.style.urls().is_own(&message.url, web) {
                continue;
            }
            let page = self.pages[&message.key].clone();
            let answer = match bridge::parse(&message.body) {
                Ok(Message::Event { name, detail }) => {
                    self.event(&message.key, &name, detail);
                    None
                }
                Ok(Message::Call { id, method, params }) => {
                    match bridge::check(&page, &method, &params) {
                        Ok(Checked::Theme) => Some((id, Ok(self.views.theme().to_json()))),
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
        self.views.evaluate(&reply.key, &reply.script());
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
        self.views.evaluate(key, &script);
    }

    /// Something happened in the view `key`'s page.
    fn event(&mut self, key: &str, name: &str, detail: Value) {
        match name {
            "hello" => self.views.evaluate(key, &theme_script(self.views.theme())),
            "focus" => self.views.focus(key),
            "blur" => self.views.blur(key),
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

#[cfg(test)]
mod tests;
