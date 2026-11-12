//! Making the bug report a draft describes, for `/report send` in
//! `polywright chat`.
//!
//! The window's Report dialog asks the launcher to list what a report can
//! hold and to build the zip from what the user chose. The chat has no
//! checklist, so it takes what the dialog starts with chosen for the same
//! draft ([`BundleItem::starts_chosen`]: the defaults and the draft's
//! runs, never a conversation), narrows the draft's runs to those the
//! report holds and dismisses the crash reports that went in, as the
//! dialog does ([`runs_in`], [`crashes_in`]), and reads back the files the
//! bug filer would read, for the exact issue the chat shows before
//! anything is filed.
//!
//! [`BundleItem::starts_chosen`]: polywright_core::diagnostics::BundleItem::starts_chosen

use std::path::PathBuf;

use polywright_core::diagnostics::{BugDraft, BundleRequest, crashes_in, runs_in};

use super::capability::{Made, Report};
use crate::report::{self, ReportParts};

/// Makes a bug report from a draft.
pub trait Reporter {
    /// The report `draft` describes, with the draft as filed with it and
    /// the text files of its zip, or why it could not be made, in words for
    /// the user.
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
        let items: Vec<_> = report::list_items(&self.parts, Some(&self.project))
            .into_iter()
            .filter(|item| item.starts_chosen(&[], &draft.runs))
            .map(|item| item.kind)
            .collect();
        let request = BundleRequest {
            project: Some(self.project.clone()),
            items: items.clone(),
            title: draft.title.clone(),
            description: draft.description.clone(),
            display_scale: None,
        };
        let bundle = report::build(&self.parts, &request)?;
        for crash in crashes_in(&items) {
            self.parts.dismiss_crash(&crash);
        }
        let files = polywright_project_agent::read_bundle(&bundle.path).unwrap_or_default();
        let draft = BugDraft {
            include_conversation: false,
            runs: runs_in(&items),
            ..draft.clone()
        };
        Ok(Report {
            draft,
            bundle,
            files,
        })
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
