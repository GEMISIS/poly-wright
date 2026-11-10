//! A part made in segments and joined, landed ([`crate::context_mcp`]'s
//! `media_join`).
//!
//! The join writes the part's one file in the run's copy, in [`JOINED`],
//! named for its slot (`.pw-joined/music.wav`). Each such file is one more
//! file the run handed back ([`outputs`]), read straight from the copy
//! rather than fetched from the run ([`staged`]), and lands as any other:
//! placed in the slot it is named for, held to the part's contract, moved
//! to where the kind keeps the part. The segments never land: they are the
//! run's own, in a region of their own. The folder is removed once landing
//! is done, or the task failed ([`clear`]).

use std::path::Path;

use polywright_core::task::RunOutput;

use crate::context_mcp::JOINED;

/// The type a joined file named `name` is: a WAV, a QuickTime movie, else
/// an MPEG-4 clip, as the join writes them.
fn mime_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("wav") => "audio/wav",
        Some("mov") => "video/quicktime",
        _ => "video/mp4",
    }
}

/// Each joined file in the copy at `dir`, as a file the run handed back,
/// by name.
pub(super) fn outputs(dir: &Path) -> Vec<RunOutput> {
    let entries = std::fs::read_dir(dir.join(JOINED)).into_iter().flatten();
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| RunOutput {
            path: format!("{JOINED}/{name}"),
            mime: mime_of(&name).to_owned(),
            name,
            sha256: None,
            size: None,
            part: false,
        })
        .collect()
}

/// The bytes of `output` read from the copy at `dir`, when it is a joined
/// file; `None` for a file to fetch from the run.
pub(super) fn staged(dir: &Path, output: &RunOutput) -> Option<Result<Vec<u8>, String>> {
    let joined = output.path.starts_with(&format!("{JOINED}/"));
    joined.then(|| {
        std::fs::read(dir.join(&output.path))
            .map_err(|error| format!("PolyWright couldn't read the joined file: {error}"))
    })
}

/// Remove the joined files' folder from the copy at `dir` (gone already is
/// as good as removed).
pub(super) fn clear(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join(JOINED));
}

#[cfg(test)]
mod tests;
