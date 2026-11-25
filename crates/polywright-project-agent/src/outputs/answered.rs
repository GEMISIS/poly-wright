//! A piece a run wrote as its answer, landed: a text block's text, a data
//! block's file ([`polywright_agents::blocks::Block::writes_answer`]).
//!
//! Such a run hands back no file. Its answer is the piece, whole, so
//! PolyWright writes it into the run's copy, in [`ANSWERED`] and named for
//! its piece, and lands it from there as any file the run handed back: read
//! straight from the copy rather than fetched ([`staged`]), held to the
//! piece's contract and reviewed as made now (a map's fill and the things
//! placed on it), moved to where the kind keeps the piece, and the item
//! recorded. A file that breaks its contract sends the same run back to
//! work with what was found ([`crate::run::shortfall`]). The folder is
//! removed however landing ends ([`Cleared`]).

use std::path::Path;

use polywright_core::kind::PartSlot;
use polywright_core::task::RunOutput;

/// The folder of a run's copy its answer is written into to land.
pub(crate) const ANSWERED: &str = ".pw-answered";

/// The type an answer that lands on `slot` is kept as: the first type it
/// takes that names one, else, for a family, that family's plain text or
/// JSON.
pub(crate) fn mime_for(slot: &PartSlot) -> String {
    let named = slot.accepts.iter().find(|pattern| !pattern.contains('*'));
    match (named, slot.accepts.first().map(String::as_str)) {
        (Some(named), _) => named.clone(),
        (None, Some(family)) if family.starts_with("application/") => "application/json".to_owned(),
        _ => "text/plain".to_owned(),
    }
}

/// `answer` as it is kept: whole, less a code fence around all of it,
/// which a model may add however it is told not to.
pub(crate) fn unfenced(answer: &str) -> &str {
    let trimmed = answer.trim();
    let inner = trimmed
        .strip_prefix("```")
        .and_then(|open| open.strip_suffix("```"))
        .and_then(|fenced| fenced.split_once('\n'))
        .map(|(_, body)| body.trim_end());
    inner.unwrap_or(trimmed)
}

/// Write `answer` into the copy at `dir` for the piece `slot`, as the
/// output named `name` that lands it; why it couldn't be, in words. An
/// answer with nothing in it is not written: the run made nothing.
pub(crate) fn stage(
    dir: &Path,
    (name, slot): (&str, &PartSlot),
    answer: &str,
) -> Result<RunOutput, String> {
    let kept = unfenced(answer);
    if kept.is_empty() {
        return Err(format!(
            "The run's answer was empty, so nothing was written for its {} piece.",
            slot.name
        ));
    }
    let path = format!("{ANSWERED}/{}", slot.name);
    let written = std::fs::create_dir_all(dir.join(ANSWERED))
        .and_then(|()| std::fs::write(dir.join(&path), kept));
    written.map_err(|error| {
        format!(
            "PolyWright couldn't write the run's answer for its {} piece: {error}",
            slot.name
        )
    })?;
    Ok(RunOutput {
        name: name.to_owned(),
        path,
        mime: mime_for(slot),
        sha256: None,
        size: Some(kept.len() as u64),
        part: false,
    })
}

/// The bytes of `output` read from the copy at `dir`, when it is an
/// answer written there; `None` for a file to fetch from the run.
pub(super) fn staged(dir: &Path, output: &RunOutput) -> Option<Result<Vec<u8>, String>> {
    let answered = output.path.starts_with(&format!("{ANSWERED}/"));
    answered.then(|| {
        std::fs::read(dir.join(&output.path))
            .map_err(|error| format!("PolyWright couldn't read the run's answer: {error}"))
    })
}

/// The answers' folder of a copy, removed when this is dropped: on every
/// way landing ends (gone already is as good as removed).
pub(super) struct Cleared<'a>(pub(super) &'a Path);

impl Drop for Cleared<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.join(ANSWERED));
    }
}

#[cfg(test)]
mod tests;
