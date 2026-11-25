//! What PolyWright's own model calls cost, kept where each belongs.
//!
//! In the live run of 2026-11-11 the setup's Leviath tasks summed to $8.81
//! while 22 turns PolyWright took itself (the Project Creator's and the
//! Project Agent's) were billed and shown nowhere. So every in-process
//! call that reached a provider is counted, whether it answered, failed,
//! was stopped or ran out of time, at what the reasoner priced it
//! ([`Usage::spent`]), on the project's ledger of calls ([`CallLedger`]):
//!
//! - a conversation's turns by conversation, and toward setting up as well
//!   while they are the setup conversation's
//!   ([`polywright_core::creation::CreationRecord::turn_spent`]);
//! - a call made for a task (a panel designer's looks) by task. It is
//!   never written into the task's record, which the task's own end, its
//!   landing and an undo all write while a look may still be coming in:
//!   kept apart, it can be neither lost nor written over. The task card,
//!   the agent page and the setup step add it to the run's cost when they
//!   read it, and a setup step keeps the two apart, so a look that ends
//!   after its task replaces the calls' part and never the run's
//!   ([`polywright_core::creation::CreationRecord::task_recosted`]);
//! - a call that chose how a piece of a kind is shown ([`crate::decide`])
//!   on a line of its own, which the project's total takes with the
//!   conversations' turns.
//!
//! The ledger is read when the service starts. A file that can't be read
//! is set aside, never written over, and the ledger knows earlier spend is
//! lost, so every total says "at least" ([`CallLedger::lost`]).
//!
//! No file is written and no event sent while the ledger's lock (or the
//! state's) is held: an event runs the panels' and the editor's observers,
//! which may read the ledger themselves. Each change is made, and its news
//! queued, under the ledger's lock, in the order the calls ended; then one
//! caller at a time drains the queue ([`Service::drain_calls`]), saving the
//! ledger as it stands and sending the news in order. A caller that finds
//! another draining leaves its news to it, which drains until the queue is
//! empty and lets go under the queue's lock, so news queued after that
//! finds no one draining and drains itself: nothing queued is left behind.
//! The UI is sent the whole ledger
//! when the project's conversation opens ([`Event::CallsSpent`]), and after
//! that only the line a call changed ([`Event::CallSpent`]).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use polywright_backend::Usage;
use polywright_core::agents::Spend;
use polywright_core::spend::{CALLS_FILE, CallFor, CallLedger, CallSpend};
use polywright_core::task::TaskRecord;
use polywright_core::worker::Event;
use polywright_core::{ConversationId, TaskId};

use crate::ledger::Ledger;
use crate::service::Service;

/// The project's ledger of calls, in memory and in its file, and what is
/// still to be saved and told.
#[derive(Debug)]
pub(crate) struct Calls {
    /// The ledger.
    ledger: Ledger<CallLedger>,
    /// What is still to be saved and told, in order.
    pending: Mutex<Pending>,
    /// Whether a caller is draining [`Calls::pending`].
    draining: AtomicBool,
}

/// What the ledger owes its file and the UI.
#[derive(Debug, Default)]
struct Pending {
    /// Whether the ledger changed since it was last saved.
    save: bool,
    /// The news to send, in the order the changes were made.
    news: VecDeque<Event>,
}

/// Lets go of draining when an observer's bug unwinds through the caller
/// draining, so the next call drains; a drain that ends lets go itself
/// ([`Service::owed`]).
struct Draining<'a>(&'a AtomicBool);

impl Drop for Draining<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(false, Ordering::SeqCst);
        }
    }
}

impl Calls {
    /// The ledger of the project at `root`, read now: empty when there is
    /// no file, and when the file can't be read, set aside and marked as
    /// knowing earlier spend is lost, which it keeps from then on.
    pub(crate) fn new(root: &Path) -> Self {
        let ledger: Ledger<CallLedger> =
            Ledger::new(root, CALLS_FILE, "the cost of PolyWright's own calls");
        if ledger.unread() {
            let mut held = ledger.lock();
            held.lost = true;
            ledger.save(&held);
        }
        Self {
            ledger,
            pending: Mutex::default(),
            draining: AtomicBool::new(false),
        }
    }

    /// What is owed, locked; taken only under the ledger's lock, or alone.
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `with` on the ledger and queue the news it gives, owing a save
    /// when `save` says so, all under one hold of the ledger's lock: the
    /// queue then keeps the order the ledger changed in, and news read from
    /// the ledger is never queued behind a change it does not carry. The
    /// ledger's lock is taken before the queue's, as [`Service::owed`]
    /// takes them.
    fn queued<T>(&self, save: bool, with: impl FnOnce(&mut CallLedger) -> (T, Option<Event>)) -> T {
        let mut held = self.ledger.lock();
        let (out, news) = with(&mut held);
        let mut pending = self.pending();
        pending.save |= save;
        pending.news.extend(news);
        out
    }

    /// Change the ledger with `change`, owing a save and `news` of it.
    fn change<T>(
        &self,
        change: impl FnOnce(&mut CallLedger) -> T,
        news: impl FnOnce(&T) -> Option<Event>,
    ) -> T {
        self.queued(true, |ledger| {
            let changed = change(ledger);
            let news = news(&changed);
            (changed, news)
        })
    }
}

/// What `usage`'s calls cost, when any reached a provider.
fn spent(usage: &Usage) -> Option<CallSpend> {
    (!usage.spent.is_empty()).then_some(usage.spent)
}

impl Service {
    /// Save the ledger, once the project has state: the interview's turns,
    /// taken before there was any.
    pub(crate) fn save_ledger(&self) {
        self.calls.pending().save = true;
        self.drain_calls();
    }

    /// Tell the UI what the project's own calls have cost, whole.
    ///
    /// Read and queued under one hold of the ledger's lock
    /// ([`Calls::queued`]): read in one hold and queued in another, a call
    /// counted between them would be followed in the queue by the older
    /// whole ledger, and the UI would show that line stale until the next
    /// call. No save is owed, since nothing changed.
    pub(crate) fn say_ledger(&self) {
        self.calls.queued(false, |ledger| {
            ((), Some(Event::CallsSpent(ledger.clone())))
        });
        self.drain_calls();
    }

    /// What the calls made for `what` have cost so far.
    pub(crate) fn calls_of(&self, what: &CallFor) -> CallSpend {
        self.calls.ledger.lock().of(what)
    }

    /// A turn of `conversation` used `usage`: count its calls on the
    /// ledger, and toward setting up when it is the setup conversation's.
    pub(crate) fn turn_spent(&self, conversation: &ConversationId, usage: &Usage) {
        let what = CallFor::Conversation(conversation.clone());
        let Some(spent) = self.calls_spent(&what, usage) else {
            return;
        };
        let counts = self.with_record(|record| record.counts_turns_of(conversation));
        if counts != Some(true) {
            return;
        }
        self.change_record(&mut |record| record.turn_spent(conversation, spent));
        self.say_spent();
    }

    /// Calls made for `task` used `usage`: count them on the ledger by the
    /// task, whether it runs, ended or is gone; and when it is one of
    /// setting up's that already ended, its step takes the task's calls as
    /// they now stand, beside the run's cost it already holds.
    pub(crate) fn task_call_spent(&self, task: &TaskId, usage: &Usage) {
        let what = CallFor::Task(task.clone());
        if self.calls_spent(&what, usage).is_none() {
            return;
        }
        // Counted before this asks whether the task ended: one ending
        // meanwhile reads the ledger as its cost is taken, so the call is in
        // one sum or the other, never neither.
        if self.with_record(|setup| setup.task_over(task)) != Some(true) {
            return;
        }
        self.change_record(&mut |setup| setup.task_recosted(task, self.calls_of(&what)));
        self.say_spent();
    }

    /// A call that chose how a piece is shown used `usage`: count it on the
    /// ledger's line for those choices.
    pub(crate) fn decide_spent(&self, usage: &Usage) {
        self.calls_spent(&CallFor::Decide, usage);
    }

    /// What `task`'s run cost, and apart what the calls made for it cost.
    pub(crate) fn task_costs(&self, task: &TaskRecord) -> (Spend, CallSpend) {
        (
            task.run_spend(),
            self.calls_of(&CallFor::Task(task.id.clone())),
        )
    }

    /// Count `usage`'s calls toward `what`, owing a save and the news of
    /// the line it changed, then drain; what they cost, or `None` when no
    /// call reached a provider.
    fn calls_spent(&self, what: &CallFor, usage: &Usage) -> Option<CallSpend> {
        let spent = spent(usage)?;
        self.calls.change(
            |ledger| ledger.add(what, spent),
            |now| {
                Some(Event::CallSpent {
                    what: what.clone(),
                    spent: *now,
                })
            },
        );
        self.drain_calls();
        Some(spent)
    }

    /// Save the ledger and send its news, in order, holding no lock: unless
    /// another caller is draining, which then takes these too.
    pub(crate) fn drain_calls(&self) {
        if self.calls.draining.swap(true, Ordering::SeqCst) {
            return;
        }
        let _draining = Draining(&self.calls.draining);
        while let Some((whole, news)) = self.owed() {
            if let Some(whole) = whole.filter(|_| self.store.exists()) {
                self.calls.ledger.save(&whole);
            }
            news.into_iter().for_each(|event| self.emit(event));
        }
    }

    /// What is owed now: the ledger as it stands when a save is owed, and
    /// the news; `None` when nothing is, having let go of draining under
    /// the queue's lock, so whoever queues next drains it.
    fn owed(&self) -> Option<(Option<CallLedger>, VecDeque<Event>)> {
        let held = self.calls.ledger.lock();
        let mut pending = self.calls.pending();
        if !pending.save && pending.news.is_empty() {
            self.calls.draining.store(false, Ordering::SeqCst);
            return None;
        }
        let whole = std::mem::take(&mut pending.save).then(|| held.clone());
        Some((whole, std::mem::take(&mut pending.news)))
    }
}

#[cfg(test)]
mod tests;
