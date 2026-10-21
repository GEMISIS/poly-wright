//! A built panel whose file isn't JSON is mended, not dropped.
//!
//! A builder writes a large panel document, and a model slips a brace or a
//! comma now and then; one that ended its turn never fixes it, and its panel
//! was dropped. So before PolyWright checks a builder's panel, a file that
//! doesn't parse goes to Muse with the exact parse error, where it is (the
//! line and column, an excerpt with a caret) and the text around it, for a
//! few exact edits ([`Edit`]). They are applied, and the file parsed again:
//! up to [`ROUNDS`] rounds, each with the error the last one left. A mended
//! file is written back for the check to read; one still broken is refused
//! as before, with its error.

use std::sync::Arc;

use polywright_backend::{CancelToken, TurnItem, TurnRequest};
use serde::Deserialize;

use crate::json_error;
use crate::panels::PanelAt;
use crate::service::Service;

/// The most rounds of edits a broken panel file gets.
pub(crate) const ROUNDS: usize = 2;

/// How many characters of the file around the error Muse is shown.
pub(crate) const AROUND: usize = 1_500;

/// What Muse is told.
pub(crate) const MEND: &str = "You fix a JSON document that does not parse. You are given the \
parser's exact error, where it is, and the text around that spot. Answer with one JSON array \
of edits and nothing else: [{\"old\": \"...\", \"new\": \"...\"}]. Each old is copied exactly \
from the text, long enough to occur exactly once in the whole document, and new is what \
replaces it. Fix only what keeps the document from parsing (a missing or extra brace, bracket, \
comma or quote); never change what it says.";

/// One exact edit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Edit {
    /// Text copied exactly from the document.
    pub(crate) old: String,
    /// What replaces it.
    pub(crate) new: String,
}

/// `text` with `edits` applied in order; `None` when one's `old` doesn't
/// occur exactly once.
pub(crate) fn apply(text: &str, edits: &[Edit]) -> Option<String> {
    let mut text = text.to_owned();
    for edit in edits {
        if edit.old.is_empty() || text.matches(edit.old.as_str()).count() != 1 {
            return None;
        }
        text = text.replacen(&edit.old, &edit.new, 1);
    }
    Some(text)
}

/// The edits in Muse's reply `reply`: its first JSON array.
pub(crate) fn edits_of(reply: &str) -> Option<Vec<Edit>> {
    let start = reply.find('[')?;
    let end = reply.rfind(']')?;
    serde_json::from_str(reply.get(start..=end)?).ok()
}

/// What Muse is asked about `text`, whose parse failed with `error`: the
/// error explained, and the text around it.
pub(crate) fn asking(text: &str, error: &serde_json::Error) -> String {
    let explained = json_error::explain(text, error);
    let at: usize = text
        .split_inclusive('\n')
        .take(error.line().saturating_sub(1))
        .map(str::len)
        .sum::<usize>()
        + error.column().saturating_sub(1);
    let from = text.floor_char_boundary(at.saturating_sub(AROUND));
    let to = text.ceil_char_boundary((at + AROUND).min(text.len()));
    let around = text.get(from..to).unwrap_or_default();
    format!(
        "The parser's error: {explained}\n\nThe document is {} characters long. The text around \
         the error (characters {from} to {to}):\n{around}",
        text.len()
    )
}

/// Mend `text` with `ask` (what Muse answers a request, or `None`), up to
/// [`ROUNDS`] rounds; the text once it parses, or `None`.
pub(crate) fn mend(text: &str, ask: &dyn Fn(String) -> Option<String>) -> Option<String> {
    let mut text = text.to_owned();
    for _ in 0..ROUNDS {
        let error = serde_json::from_str::<serde_json::Value>(&text).err()?;
        let edits = ask(asking(&text, &error)).and_then(|reply| edits_of(&reply))?;
        text = apply(&text, &edits)?;
        if serde_json::from_str::<serde_json::Value>(&text).is_ok() {
            return Some(text);
        }
    }
    None
}

impl Service {
    /// Mend the panel `id`'s file at `at` when it isn't JSON, writing it
    /// back once it is: whether it was mended.
    pub(crate) fn mend_panel(&self, at: &PanelAt<'_>, id: &str) -> bool {
        let Some(text) = at.text(id) else {
            return false;
        };
        if serde_json::from_str::<serde_json::Value>(&text).is_ok() {
            return false;
        }
        let model = self.user_settings().model;
        let reasoner = Arc::clone(&self.reasoner);
        let ask = |request: String| {
            let turn = TurnRequest {
                instructions: MEND.to_owned(),
                context: Vec::new(),
                history: vec![TurnItem::user(request)],
                tools: Vec::new(),
                model: model.clone(),
                input_types: Vec::new(),
                blobs: Default::default(),
                effort: Some("low".to_owned()),
                max_output_tokens: Some(4_000),
                cancel: CancelToken::new(),
            };
            let outcome = self.runtime.block_on(reasoner.turn(turn, Arc::new(|_| {})));
            let items = outcome.ok()?.items;
            let reply: String = items
                .iter()
                .filter_map(|item| match item {
                    TurnItem::Agent { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            Some(reply)
        };
        let Some(mended) = mend(&text, &ask) else {
            tracing::info!(panel = %id, "a built panel's file couldn't be mended");
            return false;
        };
        let written = std::fs::write(at.work.join(at.file(id)), mended);
        match written {
            Ok(()) => {
                tracing::info!(panel = %id, "a built panel's file was mended");
                true
            }
            Err(error) => {
                tracing::warn!(panel = %id, %error, "a mended panel's file couldn't be written");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;
