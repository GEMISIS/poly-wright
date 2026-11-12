//! Making the bug report a draft describes, for `/report send` in
//! `polywright chat`.
//!
//! The window's Report dialog asks the launcher to list what a report can
//! hold and to build the zip from what the user chose. The chat has no
//! checklist, so it takes what the dialog chooses on its own: everything
//! chosen by default, and the runs of the tasks the draft names. A
//! conversation is never chosen here (see [`super::capability`]'s report
//! module), and the files the bug filer would read come back with the zip,
//! for the exact issue the chat shows before anything is filed.

use std::path::PathBuf;

use polywright_core::diagnostics::{BugDraft, BundleItemKind, BundleRequest};

use super::capability::Made;
use crate::report::{self, ReportParts};

/// Makes a bug report from a draft.
pub trait Reporter {
    /// The report `draft` describes, with the text files of its zip, or why
    /// it could not be made, in words for the user.
    fn make(&self, draft: &BugDraft) -> Made;
}

/// Why a session with no [`Reporter`] makes no report.
pub const NO_REPORTER: &str = "this session can't make reports; the window's Report dialog can";

/// A [`Reporter`] that makes none.
pub struct NoReporter;

impl Reporter for NoReporter {
    fn make(&self, _: &BugDraft) -> Made {
        Err(NO_REPORTER.to_string())
    }
}

/// Makes reports about the project at `project` from `parts`, as the
/// launcher does for the window.
pub struct BundleReporter {
    /// What reports are made from.
    pub parts: ReportParts,
    /// The project the report is about.
    pub project: PathBuf,
}

impl Reporter for BundleReporter {
    fn make(&self, draft: &BugDraft) -> Made {
        let items = report::list_items(&self.parts, Some(&self.project))
            .into_iter()
            .filter(|item| match &item.kind {
                BundleItemKind::Conversation { .. } => false,
                BundleItemKind::Run {
                    task: Some(task), ..
                } => item.selected_by_default || draft.runs.contains(task),
                _ => item.selected_by_default,
            })
            .map(|item| item.kind)
            .collect();
        let request = BundleRequest {
            project: Some(self.project.clone()),
            items,
            title: draft.title.clone(),
            description: draft.description.clone(),
            display_scale: None,
        };
        let bundle = report::build(&self.parts, &request)?;
        let files = polywright_project_agent::read_bundle(&bundle.path).unwrap_or_default();
        Ok((bundle, files))
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
