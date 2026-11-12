//! Inbox entries in `polywright chat`: an agent's output whose place needs
//! the user's say, which the window lists on its Inbox page with Accept,
//! Change target and Reject.
//!
//! The service sends the whole inbox each time it changes or is asked for
//! ([`Event::Inbox`]), so each snapshot is told apart from news by the
//! entries' ids: an entry first seen is numbered from the same count as the
//! model requests and proposals and printed once, with what it changes,
//! the run it came from and where it would go. One already known prints
//! nothing again and keeps its number. One that is no longer in the inbox
//! (answered in the window, or its task undone) stops being offered and
//! counted, and the chat says so when it was still waiting. Before this,
//! the chat printed nothing for the inbox (the audit in PR #237 found it),
//! so a run that reached one could not be finished from the terminal.
//!
//! `/accept [N]` applies it where it suggests, `/retarget [N] KIND/ID`
//! points it at another item, and `/reject [N]` drops it. An inbox comes
//! for other reasons too (the opening's read, another task parking an
//! output, the window answering another entry), so an entry being
//! answered is never judged by a snapshot that still holds it: it waits
//! again only on its own refusal ([`Subject::InboxEntry`]), which the
//! service sends whenever the answer did not go through, the inbox read
//! after it included. A snapshot without it means the answer went
//! through; one that holds it pointed where the user asked is a
//! retarget's answer.
//!
//! [`Event::Inbox`]: polywright_core::Event::Inbox
//! [`Subject::InboxEntry`]: polywright_core::Subject::InboxEntry

use std::collections::BTreeSet;

use polywright_core::Command;
use polywright_core::inbox::InboxEntry;
use polywright_core::timeline::summary;

use super::{Act, Requests, numbered};

/// What the user answered an entry with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Answer {
    /// `/accept` or `/reject`: done once it is out of the inbox.
    Out,
    /// `/retarget`, to this item.
    Retarget(String),
}

/// Where an entry stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stage {
    /// Waiting for the user's answer.
    Waiting,
    /// Answered: waiting for the service to carry it out or refuse it.
    Answering(Answer),
    /// No longer in the inbox.
    Gone,
}

/// An inbox entry, as last shown.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    entry: InboxEntry,
    pub(super) stage: Stage,
}

impl Requests {
    /// The inbox as the service sent it, oldest first: what to print.
    pub fn inbox(&mut self, entries: Vec<InboxEntry>) -> String {
        let present: BTreeSet<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
        let mut text = String::new();
        for (&number, known) in &mut self.entries {
            if present.contains(known.entry.id.as_str()) {
                continue;
            }
            if known.stage == Stage::Waiting {
                text.push_str(&format!(
                    "inbox entry {number} is no longer waiting: it was answered elsewhere or \
                     withdrawn.\n"
                ));
            }
            known.stage = Stage::Gone;
        }
        for entry in entries {
            text.push_str(&self.inbox_entry(entry));
        }
        text
    }

    /// One entry of the inbox: printed in full when it is new, and again
    /// when it is back after being gone, or a retarget's answer; a repeat,
    /// or a snapshot that still holds an entry being answered, prints
    /// nothing.
    fn inbox_entry(&mut self, entry: InboxEntry) -> String {
        let number = numbered(&mut self.entry_numbers, &mut self.given, &entry.id);
        let Some(known) = self.entries.get_mut(&number) else {
            let text = shown(number, &entry);
            let stage = Stage::Waiting;
            self.entries.insert(number, Entry { entry, stage });
            return text;
        };
        let text = match &known.stage {
            Stage::Answering(Answer::Retarget(target)) if entry.target.as_ref() == Some(target) => {
                format!(
                    "inbox entry {number} now goes to {target}, and waits for you: {}\n",
                    how(number)
                )
            }
            Stage::Answering(_) => return String::new(),
            Stage::Gone => format!(
                "inbox entry {number} waits for you again: {}  {}\n",
                goes_to(&entry),
                how(number)
            ),
            Stage::Waiting => String::new(),
        };
        known.entry = entry;
        known.stage = Stage::Waiting;
        text
    }

    /// The service refused the answer to the entry `id`: it waits again,
    /// with what to print. An entry not being answered changes nothing.
    pub fn inbox_refused(&mut self, id: &str) -> String {
        let Some(&number) = self.entry_numbers.get(id) else {
            return String::new();
        };
        let known = self.entries.get_mut(&number).expect("numbered when known");
        if !matches!(known.stage, Stage::Answering(_)) {
            return String::new();
        }
        known.stage = Stage::Waiting;
        format!(
            "inbox entry {number} waits for you again: {}  {}\n",
            goes_to(&known.entry),
            how(number)
        )
    }

    /// Whether an inbox entry waits for the user's answer.
    pub(super) fn entries_wait(&self) -> bool {
        self.entries
            .values()
            .any(|known| known.stage == Stage::Waiting)
    }

    /// Whether an answer to an inbox entry is under way.
    pub(super) fn entries_busy(&self) -> bool {
        self.entries
            .values()
            .any(|known| matches!(known.stage, Stage::Answering(_)))
    }

    /// Each inbox entry waiting, by number, in full: what `/requests` lists.
    pub(super) fn entries_listed(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.entries_waiting_by()
            .map(|(number, known)| (number, shown(number, &known.entry)))
    }

    /// Each inbox entry waiting, by number, in a phrase: "inbox entry 3".
    pub(super) fn entries_waiting(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.entries_waiting_by()
            .map(|(number, _)| (number, format!("inbox entry {number}")))
    }

    fn entries_waiting_by(&self) -> impl Iterator<Item = (usize, &Entry)> + '_ {
        self.entries
            .iter()
            .filter(|(_, known)| known.stage == Stage::Waiting)
            .map(|(&number, known)| (number, known))
    }

    /// The latest inbox entry waiting.
    pub(super) fn latest_entry(&self) -> Option<usize> {
        self.entries_waiting_by().map(|(number, _)| number).last()
    }

    /// Whether `number` is an inbox entry's.
    pub(super) fn is_entry(&self, number: usize) -> bool {
        self.entries.contains_key(&number)
    }

    /// The waiting entry `number` names, or else the latest one: its
    /// number, or why there is none.
    fn waiting_entry(&self, number: Option<usize>, command: &str) -> Result<usize, String> {
        let number = match number {
            Some(number) => number,
            None => self
                .latest_entry()
                .ok_or_else(|| format!("No inbox entry is waiting for {command}.\n"))?,
        };
        match self.entries.get(&number).map(|known| &known.stage) {
            Some(Stage::Waiting) => Ok(number),
            Some(_) => Err(format!(
                "Inbox entry {number} isn't waiting for {command}.\n"
            )),
            None => Err(format!(
                "There is no inbox entry {number}; /requests lists what is open.\n"
            )),
        }
    }

    /// Answer entry `number` (or the latest) with `answer`: the command its
    /// id makes, saying `what` it does.
    fn answer_entry(
        &mut self,
        number: Option<usize>,
        (typed, what): (&str, &str),
        answer: Answer,
        command: impl FnOnce(String) -> Command,
    ) -> Act {
        let number = match self.waiting_entry(number, typed) {
            Ok(number) => number,
            Err(why) => return Act::Say(why),
        };
        let known = self.entries.get_mut(&number).expect("waiting");
        known.stage = Stage::Answering(answer);
        let said = format!("inbox entry {number}: {what}.\n");
        Act::Send(vec![command(known.entry.id.clone())], said)
    }

    /// `/accept N` on an inbox entry: apply it where it suggests.
    pub(super) fn accept_entry(&mut self, number: Option<usize>) -> Act {
        let said = ("/accept", "accepting it");
        self.answer_entry(number, said, Answer::Out, Command::InboxAccept)
    }

    /// `/reject [N]`: drop inbox entry N (or the latest).
    pub fn reject(&mut self, number: Option<usize>) -> Act {
        let said = ("/reject", "rejecting it");
        self.answer_entry(number, said, Answer::Out, Command::InboxReject)
    }

    /// `/retarget [N] KIND/ID`: point inbox entry N (or the latest) at
    /// `target`.
    pub fn retarget(&mut self, number: Option<usize>, target: String) -> Act {
        let what = format!("pointing it at {target}");
        let answer = Answer::Retarget(target.clone());
        self.answer_entry(number, ("/retarget", &what), answer, |id| {
            Command::InboxRetarget { id, target }
        })
    }
}

/// Where `entry` would go, as the window's card says it, on a line.
fn goes_to(entry: &InboxEntry) -> String {
    match &entry.target {
        Some(target) => format!("Goes to {target}.\n"),
        None => "No place suggested yet.\n".to_string(),
    }
}

/// The commands that answer entry `number`.
fn how(number: usize) -> String {
    format!(
        "/accept {number} applies it there; /retarget {number} KIND/ID points it at another \
         item; /reject {number} drops it."
    )
}

/// Entry `number` in full, as the window's card shows it: what it
/// changes, the run it came from, its diff, where it goes, and how to
/// answer.
fn shown(number: usize, entry: &InboxEntry) -> String {
    let said = summary(&entry.proposal.mutation, 1);
    let mut text = format!(
        "inbox entry {number}: {said}, waiting for you\n  From run {}\n",
        entry.run
    );
    for line in entry.diff.lines() {
        text.push_str(&format!("    {line}\n"));
    }
    text.push_str(&format!("  {}  {}\n", goes_to(entry), how(number)));
    text
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod tests;
