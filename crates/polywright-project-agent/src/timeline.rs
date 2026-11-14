//! History's timeline and the outputs inbox, on the worker.
//!
//! - **Timeline.** Every change to the model and every landing, from the
//!   mutation log ([`polywright_context::log`]), newest first
//!   ([`Event::Timeline`]). A landing is logged as it lands
//!   ([`Service::record_landed`]); undoing one from the timeline reaches
//!   the Lander through [`LanderUndo`], which the store calls.
//! - **Inbox.** Outputs waiting for the user to accept, retarget or reject
//!   ([`polywright_core::inbox`]); accepting one applies its proposal
//!   through the store.

use std::sync::{Arc, Weak};

use panel_spec::slice::Actor;
use polywright_context::item::ItemKey;
use polywright_context::log::{LandingUndo, LogQuery};
use polywright_context::{HeldPlacement, Refusal};
use polywright_core::TaskId;
use polywright_core::inbox;
use polywright_core::landing::Landing;
use polywright_core::timeline::{TimelineKind, timeline};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use serde_json::{Value, json};

use crate::resolve::model::ModelConflict;
use crate::service::Service;

/// The most entries the timeline shows.
pub(crate) const TIMELINE_LIMIT: usize = 500;

/// What undoes a landing for the store: the service's own undo, which
/// puts the task's files back through the Lander and settles what changed
/// since. It runs on its own, after the store logs the undo, so a store
/// write it makes never waits on the store's lock.
pub(crate) struct LanderUndo(pub(crate) Weak<Service>);

impl LandingUndo for LanderUndo {
    fn undo_landing(&self, task: &str, _record: &Value) -> Result<(), String> {
        let service = self
            .0
            .upgrade()
            .ok_or_else(|| "PolyWright is closing this project.".to_owned())?;
        service.undo_command(TaskId(task.to_owned()));
        Ok(())
    }
}

impl Service {
    /// Hand the store what undoes a landing.
    pub(crate) fn wire_landing_undo(self: &Arc<Self>) {
        let undo = LanderUndo(Arc::downgrade(self));
        self.model().set_landing_undo(Arc::new(undo));
    }

    /// Log that `record`'s changes landed as `landing`, for History.
    pub(crate) fn record_landed(&self, task: &TaskId, specialist: &str, landing: &Landing) {
        // A part's file it wrote is PolyWright's change, not an outside one.
        let written: Vec<String> = landing
            .landed
            .iter()
            .chain(&landing.merged)
            .cloned()
            .collect();
        self.model().expect_writes(&written);
        let lander = json!({"landed": landing.landed, "merged": landing.merged});
        let actor = Actor::Agent {
            id: specialist.to_owned(),
            run: Some(task.0.clone()),
        };
        let logged = self.model().record_landing(&task.0, lander, actor);
        crate::panel_host::logged("logging a landing", logged);
    }

    /// UndoTask: undo a landed task through its timeline entry, so the
    /// log records it (the store hands it to the Lander); a landing the log
    /// does not have is undone directly.
    pub(crate) fn undo_task(self: &Arc<Self>, task: TaskId) {
        self.spawn(Box::new(move |service| match service.landed_seq(&task) {
            Some(seq) => service.undo_entry(seq, false),
            None => service.undo_command(task),
        }));
    }

    /// The timeline entry of `task`'s landing, while it is not undone.
    fn landed_seq(&self, task: &TaskId) -> Option<u64> {
        let entries = self.model().log().entries().unwrap_or_default();
        timeline(&entries)
            .into_iter()
            .find_map(|entry| match entry.kind {
                TimelineKind::Landed { task: landed } if landed == task.0 && !entry.undone => {
                    Some(entry.seq)
                }
                _ => None,
            })
    }

    /// Send History's timeline. Read and sent under one lock, so a
    /// timeline read earlier is never sent after one read later.
    pub(crate) fn emit_timeline(&self) {
        let _in_order = crate::panel_host::lock(&self.panels.timeline);
        let query = LogQuery {
            limit: None,
            ..LogQuery::default()
        };
        let read = self.model().log().query(&query);
        let mut entries = crate::panel_host::logged("reading History", read).unwrap_or_default();
        // The query is newest first; the timeline reads oldest first.
        entries.reverse();
        let mut line = timeline(&entries);
        line.truncate(TIMELINE_LIMIT);
        self.emit(Event::Timeline(line));
    }

    /// Undo the timeline entry `seq`, as the user.
    pub(crate) fn undo_entry(self: &Arc<Self>, seq: u64, force: bool) {
        // A landing's undo needs the Lander, whether or not panels started.
        self.wire_landing_undo();
        if let Err(refusal) = self.model().undo(seq, Actor::User, force) {
            let error = refusal.panel_error();
            self.warn(format!("That change couldn't be undone: {}", error.message));
        }
        self.emit_timeline();
    }

    /// Send the outputs inbox.
    pub(crate) fn emit_inbox(&self) {
        match inbox::read(&self.project.root) {
            Ok(entries) => self.emit(Event::Inbox(entries)),
            Err(error) => self.warn(format!("Could not read the inbox: {error}")),
        }
    }

    /// Accept the inbox entry `id`: take it out (so a second press finds
    /// nothing), then apply its proposal as the user's yes to it (no longer
    /// fenced by the run's scope: `Envelope::accepted`), which its target was written
    /// into, guarded by the version its item was at when it was parked or
    /// pointed there. One its item changed since becomes a conflict on the
    /// item's card; one that can't be placed goes back in the inbox.
    pub(crate) fn inbox_accept(self: &Arc<Self>, id: &str) {
        let root = &self.project.root;
        match inbox::take(root, id) {
            Ok(Some(entry)) => match self.model().apply(entry.proposal.clone().accepted()) {
                Ok(_) => {}
                Err(Refusal::Held { item, base, .. }) => {
                    let current = ItemKey::parse(&item)
                        .ok()
                        .and_then(|key| self.model().backend().load_item(&key).ok().flatten());
                    let held = HeldPlacement {
                        key: item,
                        fed_version: base,
                        proposal: entry.proposal,
                        current,
                    };
                    self.settle_conflicts(
                        vec![ModelConflict::HeldPlacement(Box::new(held))],
                        false,
                    );
                }
                Err(refusal) => {
                    let back = inbox::append(root, &entry);
                    crate::panel_host::logged("putting an output back in the inbox", back);
                    let why = refusal.panel_error().message;
                    self.inbox_refused(id, format!("That output couldn't be placed: {why}"));
                }
            },
            Ok(None) => self.refuse(Subject::InboxEntry(id.to_string()), GONE.to_string()),
            Err(error) => self.inbox_refused(id, format!("Could not read the inbox: {error}")),
        }
        self.inbox_answered(id);
    }

    /// Reject the inbox entry `id`: drop it.
    pub(crate) fn inbox_reject(&self, id: &str) {
        match inbox::take(&self.project.root, id) {
            Ok(Some(_)) => {}
            Ok(None) => self.refuse(Subject::InboxEntry(id.to_string()), GONE.to_string()),
            Err(error) => self.inbox_refused(id, format!("Could not update the inbox: {error}")),
        }
        self.inbox_answered(id);
    }

    /// Point the inbox entry `id` at `target`.
    pub(crate) fn inbox_retarget(&self, id: &str, target: &str) {
        let version = ItemKey::parse(target)
            .ok()
            .and_then(|key| self.model().backend().load_item(&key).ok().flatten())
            .map(|record| record.version);
        match inbox::retarget(&self.project.root, id, (target, version), "") {
            Ok(Some(_)) => {}
            Ok(None) => self.refuse(Subject::InboxEntry(id.to_string()), GONE.to_string()),
            Err(error) => self.inbox_refused(id, format!("Could not update the inbox: {error}")),
        }
        self.inbox_answered(id);
    }

    /// The answer to the inbox entry `id` failed for `message`: the same
    /// warning as ever, and a refusal that names the entry, so what waits
    /// on the answer (`polywright chat`) is not left guessing from the
    /// inbox sent for other reasons.
    fn inbox_refused(&self, id: &str, message: String) {
        let subject = Subject::InboxEntry(id.to_string());
        self.refuse_with(NoticeLevel::Warning, subject, message);
    }

    /// Send the inbox after answering the entry `id`; when it can't be
    /// read, the answer is refused by name, so nothing waits on an inbox
    /// that never comes.
    fn inbox_answered(&self, id: &str) {
        match inbox::read(&self.project.root) {
            Ok(entries) => self.emit(Event::Inbox(entries)),
            Err(error) => self.inbox_refused(id, format!("Could not read the inbox: {error}")),
        }
    }
}

/// Why an answer to an inbox entry is refused when the entry is no longer
/// there: answered in another window, or its task undone.
pub(crate) const GONE: &str = "That output is no longer in the inbox.";

#[cfg(test)]
mod tests;
