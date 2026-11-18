//! The look a panel is owed when it lands.
//!
//! A panel no look judged as it was finally written is owed one while one
//! can be had ([`crate::look_desk::owed`]): one never looked at, and one
//! written again after its last look while looks remain. Its writer is
//! asked to take the look after a repair (`LOOK_AGAIN`), and one that does
//! can still repair what it finds. One that submits without it (live run
//! 10's) would land a panel nobody looked at after its last change, so
//! PolyWright takes that look itself as the task's panels are gathered
//! ([`Service::gather_panels`]): for the panels that land, once the run's
//! scope and what it delivers have decided which those are, and before
//! what their looks came to is read ([`Service::read_looks`]). Every task's
//! end comes there: one that ends while the app is open, and one read back
//! and finished after a reopen. A task that was stopped lands nothing, so
//! it takes no look.
//!
//! It is the look a writer gets: left on the look desk and judged by the
//! same vision model, rubric and measure ([`Service::judge_panel`]), told
//! what the look before found blocking, counted as one of the panel's
//! [`crate::look_desk::MOST_LOOKS`], and its cost the task's. Every
//! request is left and its judge started first, then each verdict is
//! waited for, as long as a writer waits ([`LOOK_WAIT`]) from when it was
//! asked: the looks are judged together. A look the run's own reader was
//! already judging for that very file is waited for, never started again.
//! One that can't be had leaves its verdict unjudged, and the panel lands
//! not looked at again, saying why. While they are taken, the task's
//! activity says so ([`looking`]).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use polywright_core::{Event, TaskId};

use super::{Ending, Gathered, Unlooked, join};
use crate::look_desk::{self, LOOK_POLL, LOOK_WAIT, LookFinding, LookRequest, Standing};
use crate::service::Service;

/// What a designer task's activity says while the looks the panels titled
/// `titles` are owed are taken.
pub(crate) fn looking(titles: &[&str]) -> String {
    match titles {
        [one] => format!("Looking at the {one} panel once more before it lands"),
        many => format!(
            "Looking at the {} panels once more before they land",
            join(many)
        ),
    }
}

impl Service {
    /// Take the looks the panels `added` (by id and title), written by
    /// `task` in the workspace at `work`, are owed as they land, and wait
    /// for their verdicts; nothing when the task was stopped (`ending`) or
    /// none is owed. `judging` holds the looks the run's own reader was
    /// answering, as `<id> <hash>`: one of those is waited for, not asked
    /// again. What they find is read from the look desk after
    /// ([`Service::read_looks`]), as the writer's own look would have been.
    pub(super) fn take_owed_looks(
        self: &Arc<Self>,
        (task, work): (&TaskId, &Path),
        added: &[(String, String)],
        ending: &Ending,
        judging: &BTreeSet<String>,
    ) {
        if ending.stopped {
            return;
        }
        let owed: Vec<(&str, &str, LookRequest)> = added
            .iter()
            .filter_map(|(id, title)| {
                self.owed_request(work, id)
                    .map(|request| (id.as_str(), title.as_str(), request))
            })
            .collect();
        if owed.is_empty() {
            return;
        }
        if let Some(id) = ending.activity {
            let titles: Vec<&str> = owed.iter().map(|(_, title, _)| *title).collect();
            let detail = looking(&titles);
            self.emit(Event::ActivityUpdated { id, detail });
        }
        // Every look asked, and judged, before any is waited for.
        let asked: Vec<(&str, LookRequest, Instant)> = owed
            .into_iter()
            .filter_map(|(id, _, request)| {
                let judged_now = judging.contains(&format!("{id} {}", request.hash));
                look_desk::place(work, id, &request).asked().map(|placed| {
                    if !judged_now {
                        let storage = self.storage_in(work, id);
                        self.judge_panel((task, work), storage, id, &placed);
                    }
                    (id, placed, Instant::now())
                })
            })
            .collect();
        for (id, request, at) in asked {
            look_desk::wait_for(work, id, &request, at + LOOK_WAIT, LOOK_POLL);
        }
    }

    /// The look the panel `id` written in the workspace at `work` is owed,
    /// told what the panel is for as its last look was; `None` when none
    /// is owed.
    fn owed_request(&self, work: &Path, id: &str) -> Option<LookRequest> {
        let text = std::fs::read_to_string(self.panel_file(work, id)).unwrap_or_default();
        // Its spec has just checked, so it reads.
        let request = LookRequest::for_file(work, &text, String::new()).ok();
        request.and_then(|request| {
            look_desk::owed(work, id, &request.hash).map(|brief| LookRequest { brief, ..request })
        })
    }

    /// What the looks at each panel `gathered` adds, in the workspace at
    /// `work`, came to: what would polish it, and whether it stands
    /// unrepaired or not looked at again, and why.
    pub(super) fn read_looks(&self, work: &Path, gathered: &mut Gathered) {
        let said = |found: &[LookFinding]| -> Vec<String> {
            found.iter().map(LookFinding::said).collect()
        };
        for (id, _) in &gathered.added {
            let polish = look_desk::read_verdict(work, id)
                .map(|verdict| said(verdict.polish_notes()))
                .unwrap_or_default();
            if !polish.is_empty() {
                gathered.polish.insert(id.clone(), polish);
            }
            match self.standing(work, id) {
                Standing::Passed => {}
                Standing::Unrepaired(blocking) => {
                    gathered.unrepaired.insert(id.clone(), said(&blocking));
                }
                Standing::Unlooked { found, why } => {
                    let found = said(&found);
                    gathered
                        .unlooked
                        .insert(id.clone(), Unlooked { why, found });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
