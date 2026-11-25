//! What a task's change to the project's code is held to before it lands.
//!
//! A rule a prompt alone did not keep: the project's code never reads
//! PolyWright's own folder. It is read off the task's working copy when
//! its run ends. A change that breaks it fails the task, saying which and
//! what to do instead, so nothing of it lands and whoever asked is told.

use std::path::Path;

use polywright_core::task::TaskRecord;

use crate::service::Service;

impl Service {
    /// The code files `record`'s task changed in its working copy `dir`
    /// that read PolyWright's own folder and did not before, a line each.
    fn new_own_reads(&self, dir: &Path) -> Vec<String> {
        let texts = crate::tuning::code_texts(dir);
        let roots = self.roots(&texts);
        let before = crate::tuning::code_texts(&self.project.root);
        let read_before = |file: &str| {
            before
                .iter()
                .any(|(known, text)| known == file && crate::tuning::reads_own(text, &roots))
        };
        let new: Vec<(String, String)> = texts
            .into_iter()
            .filter(|(file, _)| !read_before(file))
            .collect();
        crate::tuning::own_folder_reads(&new, &roots)
    }

    /// Why the change `record`'s task made may not land, a sentence each:
    /// nothing for a task with no working copy.
    pub(crate) fn code_refusals(&self, record: &TaskRecord) -> Vec<String> {
        let Some(workspace) = self.lander.find(&record.id) else {
            return Vec::new();
        };
        self.new_own_reads(&workspace.dir)
    }
}
