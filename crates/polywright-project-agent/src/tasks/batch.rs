//! One dispatch for several items: the same task once for each item it
//! fills, asked about once ([`Service::dispatch_call`]). One with later
//! steps is a plan in order ([`crate::chains`]).

use std::collections::BTreeSet;
use std::sync::Arc;

use polywright_backend::tools::{DispatchArgs, DispatchCall};
use polywright_core::ConversationId;
use polywright_core::conversation::Question;
use polywright_core::item::ItemKey;

use super::question::dispatch_question;
use crate::conversation::Purpose;
use crate::policy;
use crate::service::Service;

/// What a call naming both a target and targets is told.
pub(crate) const BOTH: &str = "Name the item to fill as target, or several as targets, not both.";

/// The dispatches `asked` is: itself, or one for each of its targets, in
/// their order, each titled after its item. A target named twice is one.
pub(crate) fn each(asked: DispatchCall) -> Result<Vec<DispatchArgs>, String> {
    let DispatchCall { args, targets, .. } = asked;
    if targets.is_empty() {
        return Ok(vec![args]);
    }
    if args.target.is_some() {
        return Err(BOTH.to_string());
    }
    let mut seen = BTreeSet::new();
    targets
        .into_iter()
        .filter(|target| seen.insert(target.clone()))
        .map(|target| {
            let key = ItemKey::parse(&target)?;
            Ok(DispatchArgs {
                title: format!("{}: {}", args.title, key.id.0),
                target: Some(target),
                ..args.clone()
            })
        })
        .collect()
}

/// Guide me's question before the dispatches `all`, of one task for
/// several items: what a single one asks, saying each item it fills.
pub(crate) fn batch_question(title: &str, all: &[DispatchArgs]) -> Question {
    let first = &all[0];
    let filled: Vec<&str> = all.iter().filter_map(|one| one.target.as_deref()).collect();
    let mut question = dispatch_question(first);
    question.prompt = format!(
        "Run the {} specialist on \"{title}\", once for each of {} items?\n\n{}\n\nOne task \
         each, filling: {}.",
        first.specialist,
        all.len(),
        first.task,
        filled.join(", ")
    );
    question
}

impl Service {
    /// dispatch_specialist as the Project Agent calls it: one dispatch
    /// ([`Service::dispatch`]), or one for each of its targets. Those are
    /// checked together, so nothing starts when one can't, asked about
    /// once, and each then runs on its own.
    pub(crate) fn dispatch_call(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        asked: DispatchCall,
    ) -> Result<Option<String>, String> {
        // Later steps make it a plan in order ([`crate::chains`]).
        if !asked.then.is_empty() {
            return self.dispatch_chain(id, call, asked);
        }
        let title = asked.args.title.clone();
        let mut all = each(asked)?;
        if all.len() == 1 {
            return self.dispatch(id, call, all.remove(0));
        }
        let all = all
            .into_iter()
            .map(|args| self.runnable(id, args))
            .collect::<Result<Vec<_>, _>>()?;
        if policy::ask_before_dispatch(&self.preferences(), self.spends(&all[0].specialist)) {
            let question = batch_question(&title, &all);
            self.pose(id, call, question, Purpose::Batch(all));
            return Ok(None);
        }
        match self.begin_each(id, call, all) {
            (said, false) => Ok(Some(said)),
            (said, true) => Err(said),
        }
    }

    /// Start the dispatches the user said yes to, and tell their call.
    pub(crate) fn batch_confirmed(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        all: Vec<DispatchArgs>,
    ) {
        let (said, failed) = self.begin_each(id, call, all);
        self.complete(id, call, said, failed);
    }

    /// Start each of `all`: what each said, a line each, and whether none
    /// started.
    fn begin_each(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        all: Vec<DispatchArgs>,
    ) -> (String, bool) {
        let mut began = 0;
        let lines: Vec<String> = all
            .into_iter()
            .map(|args| {
                let title = args.title.clone();
                match self.begin_task(id, call, args, None) {
                    Ok(task) => {
                        began += 1;
                        task.words(&title)
                    }
                    Err(problem) => format!("“{title}” did not start: {problem}"),
                }
            })
            .collect();
        (lines.join("\n"), began == 0)
    }
}

#[cfg(test)]
mod tests;
