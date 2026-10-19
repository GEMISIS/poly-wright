//! A bug report the Project Agent drafted or filed.
//!
//! The agent drafts a report from what it knows (`Event::BugReportDraft`);
//! the shell opens the Report dialog with it, for the user to check what
//! goes in before anything is filed. Filing it on GitHub
//! (`Command::FileBugReport`) answers with the issue's address
//! (`Event::BugReportFiled`) or a refusal about `Subject::BugReport`.

use polywright_core::diagnostics::BugDraft;

/// Where a bug report from the Project Agent stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BugReport {
    /// A draft the Report dialog has yet to take.
    pub(crate) draft: Option<BugDraft>,
    /// Whether a report is being filed.
    pub(crate) filing: bool,
    /// The last filed issue's address.
    pub(crate) filed: Option<String>,
    /// Why filing was refused, in plain words.
    pub(crate) refusal: Option<String>,
    /// Whether the task runner can reach GitHub, so a report can be filed
    /// from PolyWright rather than in the browser.
    pub(crate) github_mcp: bool,
}

impl BugReport {
    /// The agent drafted a report, replacing any draft not yet taken.
    pub(crate) fn drafted(&mut self, draft: BugDraft) {
        self.draft = Some(draft);
    }

    /// The report was filed at `url`.
    pub(crate) fn filed(&mut self, url: String) {
        self.filing = false;
        self.refusal = None;
        self.filed = Some(url);
    }

    /// Filing was refused, for `message`.
    pub(crate) fn refused(&mut self, message: String) {
        self.filing = false;
        self.refusal = Some(message);
    }
}
