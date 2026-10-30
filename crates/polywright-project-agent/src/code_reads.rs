//! The binding manifest at work ([`polywright_context::bound::reads`]):
//! the read sites a coder declares are checked against its code before they
//! are kept, kept when its change lands, and checked again by the gap
//! review against the code as it is.
//!
//! - **When the coder's task ends** ([`Service::keep_code_files`]): each
//!   read site in its report is checked against its working copy, its items
//!   as the task left them (their values files, their bound constants). One
//!   that reads (its line found again when it moved) stays in the report;
//!   one that doesn't is taken out, with why, as a note on the task.
//! - **When its change lands** ([`Service::keep_reads`]): the report's read
//!   sites join the project's manifest, each replacing the one for its
//!   item's field.
//! - **In the gap review** ([`read_gaps`]): a read site that no longer
//!   reads is a gap, and so is a value bound to the code (in its item's
//!   values file, or a marked constant) that nothing reads; and only a
//!   value with a read site that reads, or a constant the code defines
//!   once, counts as read for the panels ([`crate::tuning::read_fields`]).

use std::collections::BTreeSet;
use std::path::Path;

use panel_spec::path::ProjectPath;
use polywright_context::bound::reads::{Code, CodeReads, ReadSite, verify};
use polywright_context::bound::{VALUES_SLOT, values_of};
use polywright_context::stage::StagedRun;
use polywright_core::item::ItemRecord;
use polywright_core::report::TaskReport;
use polywright_core::store::FsStateStore;
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};

use crate::service::Service;

/// Whether some code among `texts` loads the project file `path`: names
/// it, or its folder (for a path the code builds).
pub(crate) fn loaded(texts: &[(String, String)], path: &str) -> bool {
    let folder = path
        .rsplit_once('/')
        .map(|(folder, _)| format!("{folder}/"));
    texts.iter().any(|(_, text)| {
        text.contains(path) || folder.as_ref().is_some_and(|folder| text.contains(folder))
    })
}

/// Each of `sites` checked against the code under `dir` (`texts`) and
/// `record` as they are ([`verify`]).
pub(crate) fn checked(
    dir: &Path,
    record: &ItemRecord,
    texts: &[(String, String)],
    sites: &[ReadSite],
) -> Vec<Result<ReadSite, String>> {
    let text = |path: &ProjectPath| crate::references::small_text(&dir.join(path.as_str()));
    let loads = |path: &str| loaded(texts, path);
    let code = Code {
        record,
        text: &text,
        loads: &loads,
    };
    sites.iter().map(|site| verify(site, &code)).collect()
}

/// `site` in words, with why it doesn't read.
fn unread_site(site: &ReadSite, why: &str) -> String {
    format!(
        "{}'s {} is declared read at {}:{}, but {why}",
        site.item, site.field, site.path, site.line
    )
}

/// The fields `record` binds to the code: the members of its values files
/// and the fields of its constants, among `fields`.
fn bound_fields(dir: &Path, record: &ItemRecord, fields: &BTreeSet<String>) -> BTreeSet<String> {
    let values = record.parts.iter().filter(|part| part.slot == VALUES_SLOT);
    let members = values.filter_map(|part| {
        let bytes = std::fs::read(dir.join(part.path.as_str())).ok()?;
        values_of(&bytes).ok()
    });
    let mut bound: BTreeSet<String> = members
        .flat_map(|members| members.into_iter().map(|(key, _)| key))
        .collect();
    bound.extend(record.constants.iter().map(|binding| binding.field.clone()));
    bound.retain(|field| fields.contains(field));
    bound
}

/// The gaps in where the code under `root` (`texts`) reads `record`'s
/// values, of its kind's `tunable` fields, by `reads`: each read site of it
/// that no longer reads, and each value bound to the code that nothing
/// reads ([`crate::tuning::read_fields`]), a line each.
pub(crate) fn read_gaps(
    root: &Path,
    record: &ItemRecord,
    texts: &[(String, String)],
    reads: &CodeReads,
    tunable: &BTreeSet<String>,
) -> Vec<String> {
    let key = record.key().to_string();
    let sites: Vec<ReadSite> = reads.of(&key).cloned().collect();
    let mut lines: Vec<String> = sites
        .iter()
        .zip(checked(root, record, texts, &sites))
        .filter_map(|(site, read)| {
            read.err()
                .map(|why| format!("{}.", unread_site(site, &why)))
        })
        .collect();
    let read = crate::tuning::read_fields(root, record, texts, reads);
    for field in bound_fields(root, record, tunable).difference(&read) {
        lines.push(format!(
            "{key}'s {field} is bound to the code, but nothing reads it: read it where it is used \
             and name that line in the coder's bindings, or take it out of the item's values."
        ));
    }
    lines
}

impl Service {
    /// What `record`'s task left in its working copy kept as items' files
    /// ([`Service::keep_laid_out_files`]), then the read sites its report
    /// declares checked against it.
    pub(crate) fn keep_code_files(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) {
        self.keep_laid_out_files(record, status, result);
        self.check_reads(record, result);
    }

    /// The read sites `result`'s report declares, checked against
    /// `record`'s working copy: those that read stay, each at the line that
    /// reads; the others are taken out, a note each.
    fn check_reads(&self, record: &TaskRecord, result: &mut TaskResult) {
        let Some(TaskReport::Code(report)) = &mut result.report else {
            return;
        };
        if report.bindings.is_empty() {
            return;
        }
        let workspace = self.lander.find(&record.id);
        let dir = workspace.map_or_else(|| self.project.root.clone(), |workspace| workspace.dir);
        let staged = StagedRun::new(&self.project.root, &record.id.0);
        let store = FsStateStore::new(&dir);
        let items =
            crate::place::overlaid(self.store.as_ref(), &store, &staged).unwrap_or_default();
        let texts = crate::tuning::code_texts(&dir);
        let mut kept = Vec::new();
        for site in std::mem::take(&mut report.bindings) {
            let item = items
                .iter()
                .find(|item| item.key().to_string() == site.item);
            let read = match item {
                Some(item) => checked(&dir, item, &texts, std::slice::from_ref(&site)).remove(0),
                None => Err(format!("there is no item {}", site.item)),
            };
            match read {
                Ok(read) => kept.push(read),
                Err(why) => result.notes.push(format!(
                    "{}; it is left out of the project's binding manifest.",
                    unread_site(&site, &why)
                )),
            }
        }
        report.bindings = kept;
    }

    /// `record`'s report's read sites, kept in the project's binding
    /// manifest now that its change landed. A manifest that can't be read or
    /// written is said in the log; the gap review finds the values unread.
    pub(crate) fn keep_reads(&self, record: &TaskRecord) {
        let sites = match record
            .result
            .as_ref()
            .and_then(|result| result.report.as_ref())
        {
            Some(TaskReport::Code(report)) if !report.bindings.is_empty() => &report.bindings,
            _ => return,
        };
        let kept = self.store.load_reads().and_then(|mut reads| {
            reads.keep(sites);
            self.store.save_reads(&reads)
        });
        if let Err(error) = kept {
            tracing::warn!(%error, "the binding manifest could not be kept");
        }
    }
}

#[cfg(test)]
mod tests;
