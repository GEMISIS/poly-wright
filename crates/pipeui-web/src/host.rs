//! pipeui's web host: the webviews' lifecycle ([`Views`]), the pages'
//! messages ([`crate::bridge`]), the instance registry
//! ([`crate::registry`]), the payloads handed over by address
//! ([`PipeStore`]) and live reload, frame by frame.
//!
//! The UI calls, on its own thread:
//!
//! - [`Host::sync`] each frame with every web view and where it goes;
//! - [`Host::deliver`] for each signal the panel's engine sends to a web
//!   element's input port;
//! - [`Host::drain`] for what the pages emitted, already checked, to hand
//!   to the engine as element events;
//! - [`Host::files_changed`] when project files change, which reloads
//!   live sites;
//! - [`Host::take_page_problems`] for what went wrong in the pages since
//!   the last call, to show on their elements;
//! - [`Host::stats`] and [`Host::next_wake`] for the debug window and the
//!   next repaint.
//!
//! The adapter answers the protocol off the UI thread with
//! [`Host::server`], and posts the pages' IPC messages to
//! [`Host::messenger`].

use std::collections::{BTreeMap, BTreeSet};

use pipeui_core::payload::Signal;
use pipeui_core::wellknown::EVENT;

use crate::bridge::{self, Emitted, Encoder, PageMessage};
use crate::inbox::{Inbox, Messenger};
use crate::pipe::PipeStore;
use crate::problems::PageProblems;
use crate::registry::Registry;
use crate::script::{deliver_script, init_script, refused_script, reload_script, theme_script};
use crate::serve::Server;
use crate::views::{Frame, PanelView, Views};
use crate::{Source, Theme, Urls, WebPage, WebStats};

/// What makes a webview for a page, given the script to run before it
/// (`None` for a site): the adapter's, or a test's.
pub type MakeView<'a, V> = dyn FnMut(&WebPage, Option<String>) -> Result<V, String> + 'a;

/// A refused message or delivery, for the UI's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The view.
    pub key: String,
    /// What went wrong.
    pub why: String,
}

/// The web host.
pub struct Host<V> {
    /// How addresses are spelled.
    urls: Urls,
    /// The webviews.
    views: Views<V>,
    /// What the adapter posts the pages' messages to.
    inbox: Inbox,
    /// Each view's ports and latest values.
    registry: Registry,
    /// Payloads handed over by address.
    pipes: PipeStore,
    /// What the pages emitted since the last drain.
    emitted: Vec<Emitted>,
    /// What was refused since the last [`Host::take_problems`].
    problems: Vec<Problem>,
    /// What went wrong in each view's page since it last loaded.
    page_problems: BTreeMap<String, PageProblems>,
    /// The views whose page problems changed since the last
    /// [`Host::take_page_problems`].
    page_changed: BTreeSet<String>,
    /// How many live reloads it has sent, for cache-busting.
    reloads: u64,
}

impl<V: PanelView> Host<V> {
    /// A host with no webviews, spelling addresses with `urls`.
    pub fn new(urls: Urls) -> Self {
        Self {
            urls,
            views: Views::new(theme_script),
            inbox: Inbox::new(),
            registry: Registry::new(),
            pipes: PipeStore::new(),
            emitted: Vec::new(),
            problems: Vec::new(),
            page_problems: BTreeMap::new(),
            page_changed: BTreeSet::new(),
            reloads: 0,
        }
    }

    /// Where the adapter's IPC handlers post the pages' messages.
    pub fn messenger(&self) -> Messenger {
        self.inbox.messenger()
    }

    /// What answers the protocol, for the adapter's request threads.
    pub fn server(&self) -> Server {
        Server::new(self.urls, self.pipes.clone())
    }

    /// How addresses are spelled.
    pub fn urls(&self) -> Urls {
        self.urls
    }

    /// The views with a webview, by key.
    pub fn views(&self) -> Vec<&str> {
        self.views.keys()
    }

    /// The view whose page has the keyboard, if one does.
    pub fn focused(&self) -> Option<&str> {
        self.views.focused()
    }

    /// The counts, for the debug window.
    pub fn stats(&self) -> WebStats {
        self.views.stats()
    }

    /// In how many seconds the host needs another sync, if it does.
    pub fn next_wake(&self) -> Option<f64> {
        self.views.next_wake()
    }

    /// Whether the view `key`'s page is listening.
    pub fn is_ready(&self, key: &str) -> bool {
        self.registry.get(key).is_some_and(|entry| entry.is_ready())
    }

    /// Bring the webviews in line with `frame`, making the ones that show
    /// for the first time with `create`, which gets the page and the script
    /// to run before it (`None` for a site, which gets no bridge). Returns
    /// each view whose webview could not be made, by key, with why.
    pub fn sync(&mut self, frame: &Frame, create: &mut MakeView<'_, V>) -> Vec<(String, String)> {
        let pages: Vec<&WebPage> = frame.surfaces.iter().map(|s| &s.page).collect();
        self.registry.sync(&pages);
        let synced = self
            .views
            .sync(frame, &mut |page: &WebPage, theme: &Theme| {
                let script = match page.source {
                    Source::Site { .. } => None,
                    _ => Some(init_script(theme, &page.ports)),
                };
                create(page, script)
            });
        for key in synced.created.iter().chain(&synced.closed) {
            self.registry.set_ready(key, false);
        }
        for key in &synced.closed {
            self.pipes.forget(key);
            if self.page_problems.remove(key).is_some() {
                self.page_changed.insert(key.clone());
            }
        }
        synced.failures
    }

    /// Deliver `signal` to the view `key`'s input `port`: kept as the
    /// port's latest value when it is one, and sent now if the page is
    /// listening.
    ///
    /// # Errors
    ///
    /// Why it can't be: no such view, a port it doesn't accept, a media
    /// type that doesn't fit, or a payload that can't be handed over.
    pub fn deliver(&mut self, key: &str, port: &str, signal: &Signal) -> Result<(), String> {
        if self.registry.offer(key, port, signal)? {
            self.send(key, port, signal)?;
        }
        Ok(())
    }

    /// Send `signal` on `port` to the view `key`'s page.
    fn send(&mut self, key: &str, port: &str, signal: &Signal) -> Result<(), String> {
        let seq = self.registry.next_seq();
        let encoder = Encoder {
            urls: self.urls,
            pipes: &self.pipes,
            key,
        };
        let delivery = bridge::encode(&encoder, port, seq, signal)?;
        self.views.evaluate(key, &deliver_script(&delivery));
        Ok(())
    }

    /// Read what the pages posted, answering what the host can (the
    /// theme, the replay, refusals), and return what they emitted, each
    /// checked against the view's declared ports, with only the latest of
    /// each value port kept.
    pub fn drain(&mut self) -> Vec<Emitted> {
        for message in self.inbox.take() {
            let Some(page) = self.views.page(&message.key) else {
                continue;
            };
            // A served site has no bridge, but the webview still gives it
            // an IPC channel: nothing it posts counts.
            let site = matches!(page.source, Source::Site { .. });
            if site || !self.urls.is_own(&message.url, page) {
                continue;
            }
            let key = message.key;
            match bridge::parse(&message.body) {
                Ok(PageMessage::Hello) => {
                    self.registry.set_ready(&key, false);
                    self.views.evaluate(&key, &theme_script(self.views.theme()));
                    if self.page_problems.remove(&key).is_some() {
                        self.page_changed.insert(key);
                    }
                }
                Ok(PageMessage::Ready) => self.ready(&key),
                Ok(PageMessage::Focus) => self.views.focus(&key),
                Ok(PageMessage::Blur) => self.views.blur(&key),
                Ok(PageMessage::Emit {
                    port,
                    mime,
                    encoding,
                    data,
                }) => self.emit(&key, &port, &mime, encoding, &data),
                Ok(PageMessage::Problem(problem)) => {
                    let kept =
                        self.page_problems
                            .entry(key.clone())
                            .or_insert_with(|| PageProblems {
                                key: key.clone(),
                                ..PageProblems::default()
                            });
                    if kept.add(problem) {
                        self.page_changed.insert(key);
                    }
                }
                Err(why) => self.problem(&key, why),
            }
        }
        coalesced(std::mem::take(&mut self.emitted))
    }

    /// The view `key`'s page is listening: replay its latest values, and
    /// tell the panel when it declared `ready`.
    fn ready(&mut self, key: &str) {
        self.registry.set_ready(key, true);
        for (port, signal) in self.registry.latest(key) {
            if let Err(why) = self.send(key, &port, &signal) {
                self.problem(key, why);
            }
        }
        let declared = self
            .registry
            .get(key)
            .is_some_and(|entry| entry.ports.emit("ready").is_some());
        if declared {
            let event = pipeui_core::wellknown::Event::new("ready");
            let mime = pipeui_core::mime::Mime::parse(EVENT).unwrap_or(pipeui_core::Mime::json());
            let value = serde_json::to_value(event).unwrap_or_default();
            self.emitted.push(Emitted {
                key: key.to_owned(),
                port: "ready".to_owned(),
                signal: Signal::Event(pipeui_core::Payload::json_as(mime, &value)),
            });
        }
    }

    /// The view `key`'s page emitted `data` on `port`.
    fn emit(
        &mut self,
        key: &str,
        port: &str,
        mime: &str,
        encoding: bridge::Encoding,
        data: &serde_json::Value,
    ) {
        let ports = self
            .registry
            .get(key)
            .map(|entry| entry.ports.clone())
            .unwrap_or_default();
        match bridge::check_emit(&ports, port, mime, encoding, data) {
            Ok(signal) => self.emitted.push(Emitted {
                key: key.to_owned(),
                port: port.to_owned(),
                signal,
            }),
            Err(why) => {
                self.views.evaluate(key, &refused_script(port, &why));
                self.problem(key, why);
            }
        }
    }

    /// Note that something from or for the view `key` was refused.
    fn problem(&mut self, key: &str, why: String) {
        self.problems.push(Problem {
            key: key.to_owned(),
            why,
        });
    }

    /// What was refused since the last call.
    pub fn take_problems(&mut self) -> Vec<Problem> {
        std::mem::take(&mut self.problems)
    }

    /// Each view whose page's problems changed since the last call, with
    /// all of them since it last loaded (none when it reloaded).
    pub fn take_page_problems(&mut self) -> Vec<PageProblems> {
        let changed = std::mem::take(&mut self.page_changed);
        changed
            .into_iter()
            .map(|key| {
                self.page_problems
                    .get(&key)
                    .cloned()
                    .unwrap_or(PageProblems {
                        key,
                        ..PageProblems::default()
                    })
            })
            .collect()
    }

    /// The project files `paths` changed: reload each live site they are
    /// in, only its stylesheets when every changed file of it is one.
    pub fn files_changed(&mut self, paths: &[String]) {
        let keys: Vec<(String, bool)> = self
            .views
            .pages()
            .into_iter()
            .filter_map(|page| {
                let Source::Site {
                    dir, live: true, ..
                } = &page.source
                else {
                    return None;
                };
                let prefix = format!("{dir}/");
                let mine: Vec<&String> = paths
                    .iter()
                    .filter(|path| path.starts_with(&prefix))
                    .collect();
                let css_only = mine
                    .iter()
                    .all(|path| path.to_ascii_lowercase().ends_with(".css"));
                (!mine.is_empty()).then(|| (page.key.clone(), css_only))
            })
            .collect();
        for (key, css_only) in keys {
            self.reloads += 1;
            self.views
                .evaluate(&key, &reload_script(css_only, self.reloads));
        }
    }
}

/// `emitted` with only the latest of each view's values on a port (a value
/// port is hot: only its latest counts), so a page sending a 60 Hz cursor
/// or state between two frames costs one delivery, never a stale one.
/// Events and stream chunks all pass, in order.
fn coalesced(emitted: Vec<Emitted>) -> Vec<Emitted> {
    let mut later: BTreeSet<(String, String)> = BTreeSet::new();
    let mut kept: Vec<Emitted> = emitted
        .into_iter()
        .rev()
        .filter(|emit| {
            let value = matches!(emit.signal, Signal::Value(_));
            !value || later.insert((emit.key.clone(), emit.port.clone()))
        })
        .collect();
    kept.reverse();
    kept
}

#[cfg(test)]
mod tests;
