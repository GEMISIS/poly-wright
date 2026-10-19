//! Filing a bug report from the Project Agent, which is not available yet.

use std::path::PathBuf;

use polywright_core::diagnostics::{BugDraft, BundleResult};
use polywright_core::store::StateStore;
use polywright_core::{Command, Subject};

use super::support::*;
use crate::service::FILING_NOT_AVAILABLE;

#[test]
fn filing_a_bug_report_is_refused_for_now() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::FileBugReport {
        draft: BugDraft {
            title: "It crashed".to_string(),
            description: "On launch".to_string(),
            include_conversation: false,
            runs: Vec::new(),
        },
        bundle: BundleResult {
            path: PathBuf::from("/tmp/polywright-report.zip"),
            summary_markdown: String::new(),
            included: Vec::new(),
            excluded: Vec::new(),
        },
    });
    assert_eq!(h.refused(&Subject::BugReport), FILING_NOT_AVAILABLE);
    h.stop();
}

#[test]
fn the_test_store_lists_conversations_as_its_inner_store_does() {
    let rig = Rig::new(Vec::new());
    assert_eq!(
        rig.store.list_conversations().unwrap(),
        rig.store.inner.list_conversations().unwrap()
    );
}
