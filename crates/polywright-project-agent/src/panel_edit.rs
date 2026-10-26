//! How a structured panel tool changes a panel's file: under a lock on the
//! panel (builders of its sections work at once), within the caller's
//! section, checked before it is written.
//!
//! An edit is applied to a copy of the panel's document and checked with
//! PolyWright's own panel check, as it was before and as it would be
//! after. One that brings an error the panel didn't have (a port that
//! isn't there, types that don't meet, a transform whose file or test
//! fails) is refused, naming what is wrong by id, and nothing is kept: the
//! assets it wrote for the check are put back as they were. A panel still
//! being built may have errors it already had: those are listed, never a
//! reason to refuse. What is written is answered with the panel's outline
//! ([`crate::panel_doc::outline`]) and its problems, never the whole file.
//!
//! Every read and write of a panel, and of its sections' plan, holds the
//! panel's lock, and every file is replaced whole (written aside, then
//! renamed over it), so no reader ever sees half of one.

use std::collections::BTreeMap;
use std::path::PathBuf;

use pipeui_core::{Code, Diagnostic, Report};
use polywright_core::files::write_atomic;
use polywright_core::panel::valid_panel_id;
use serde_json::Value;

use crate::PanelValidator;
use crate::panel_assets::panel_folder;
use crate::panel_check::CheckSite;
use crate::panel_doc;
use crate::panel_sections::{self, Plan, Scope, owns};
use crate::pipeline::{LandingAssets, panel_file};

/// What assets held before an edit wrote them: each file, and its bytes
/// (`None` where there was none).
type Kept = Vec<(PathBuf, Option<Vec<u8>>)>;

/// The most problems of each severity an answer lists.
pub(crate) const MAX_LISTED: usize = 12;

/// What an edit did: in words, the assets it brings (by path in the
/// panel's folder), and the sections' plan and other workspace files to
/// keep with it (by path in the workspace).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Change {
    /// What it did.
    pub(crate) said: String,
    /// (path, content) to write in the panel's folder.
    pub(crate) assets: Vec<(String, String)>,
    /// The panel's sections' plan, kept when it is given.
    pub(crate) plan: Option<Plan>,
    /// (path, content) to write in the workspace once the panel is.
    pub(crate) files: Vec<(String, String)>,
}

impl From<String> for Change {
    fn from(said: String) -> Self {
        Self {
            said,
            ..Self::default()
        }
    }
}

/// What an edit is told besides the panel's document (a blank one when it
/// has no file yet): the caller's section, the panel's plan, and whether
/// the file is new.
pub(crate) struct Editing<'a> {
    /// The caller's section, when it passed one.
    pub(crate) scope: Option<Scope<'a>>,
    /// The panel's sections' plan, when it has one.
    pub(crate) plan: Option<&'a Plan>,
    /// Whether the panel had no file.
    pub(crate) new: bool,
}

/// An edit of the panel's document.
pub(crate) type Edit<'a> = dyn FnMut(&mut Value, &Editing<'_>) -> Result<Change, String> + 'a;

/// A panel tool's site: where the panel is, and its check.
pub(crate) struct Site<'a> {
    /// The workspace, project and storage.
    pub(crate) check: &'a CheckSite,
    /// PolyWright's panel check.
    pub(crate) validate: &'a PanelValidator,
}

/// How an edit may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Allow {
    /// Whether it may change the whole panel while its sections are
    /// being built (declaring them again).
    pub(crate) while_building: bool,
    /// Whether it may start over a file that isn't a panel.
    pub(crate) over_broken: bool,
}

impl Site<'_> {
    /// The panel `panel`'s file, by path in the workspace.
    pub(crate) fn file(&self, panel: &str) -> PathBuf {
        self.check.work.join(panel_file(self.check.storage, panel))
    }

    /// The panel `panel`'s folder in the workspace.
    pub(crate) fn folder(&self, panel: &str) -> PathBuf {
        panel_folder(&self.check.work, self.check.storage, panel)
    }

    /// The panel `panel`'s document: `Ok(None)` when it has no file. Hold
    /// the panel's lock ([`Site::lock`]) while reading it.
    pub(crate) fn read(&self, panel: &str) -> Result<Option<Value>, String> {
        let file = self.file(panel);
        let Ok(text) = std::fs::read_to_string(&file) else {
            return Ok(None);
        };
        let doc: Value = crate::json_error::parse(&text).map_err(|error| {
            format!(
                "the panel's file isn't a panel document ({error}); polywright__panel_from_recipe \
                 can make it afresh"
            )
        })?;
        Ok(Some(match doc.get(polywright_core::panel::PIPEUI_KEY) {
            Some(inner @ Value::Object(_)) => inner.clone(),
            _ => doc,
        }))
    }

    /// The check's report on `doc`, the panel `panel`.
    pub(crate) fn report(&self, panel: &str, doc: &Value) -> Report {
        let site = self.check;
        let assets = LandingAssets::new(&site.work, &site.project, site.storage, panel, None);
        (self.validate)(doc, &assets)
    }

    /// Edit the panel `panel` with `edit`, within `section` when one is
    /// given, as [the module](self) says; what it did, the outline and the
    /// problems, or why it was refused.
    pub(crate) fn edit(
        &self,
        panel: &str,
        section: Option<&str>,
        allow: Allow,
        edit: &mut Edit<'_>,
    ) -> Result<String, String> {
        let _lock = self.lock(panel)?;
        let read = match self.read(panel) {
            Err(_) if allow.over_broken => None,
            read => read?,
        };
        let new = read.is_none();
        let doc = read.unwrap_or_else(|| panel_doc::blank(panel, panel));
        let plan = panel_sections::load(&self.check.work, panel);
        let scope = scoped(plan.as_ref(), section)?;
        if scope.is_none() && plan.as_ref().is_some_and(Plan::building) && !allow.while_building {
            return Err(BUILDING.to_string());
        }
        let editing = Editing {
            scope,
            plan: plan.as_ref(),
            new,
        };
        let mut changed = doc.clone();
        let change = edit(&mut changed, &editing)?;
        let kept = self.write_assets(panel, &change.assets)?;
        let checked = self.check_and_write(panel, &doc, &changed, &change);
        if checked.is_err() {
            self.put_back(panel, kept);
        }
        let after = checked?;
        Ok(format!(
            "Done: {}.\n{}",
            change.said,
            answer(&changed, &after, section)
        ))
    }

    /// Check `changed` against `doc`, and write it and what `change` keeps
    /// with it when it brings no error; the report on it.
    fn check_and_write(
        &self,
        panel: &str,
        doc: &Value,
        changed: &Value,
        change: &Change,
    ) -> Result<Report, String> {
        let before = self.report(panel, doc);
        let after = self.report(panel, changed);
        let brought = brought(doc, &before, changed, &after);
        if !brought.is_empty() {
            let hint = match container_error(changed, &after, &brought) {
                true => format!("\n{CONTAINER_HINT}"),
                false => String::new(),
            };
            return Err(format!(
                "Refused: the panel is as it was. The change would bring these errors:\n{}{hint}",
                brought.join("\n")
            ));
        }
        // What goes with the panel first, then the panel, then its plan: a
        // plan never names roots its panel doesn't have.
        let work = &self.check.work;
        for (path, text) in &change.files {
            write_atomic(&work.join(path), text.as_bytes())
                .map_err(|error| format!("{path} can't be written: {error}"))?;
        }
        let text = format!("{changed:#}\n");
        write_atomic(&self.file(panel), text.as_bytes())
            .map_err(|error| format!("the panel's file can't be written: {error}"))?;
        if let Some(plan) = &change.plan {
            panel_sections::save(work, panel, plan)
                .map_err(|error| format!("the sections' plan can't be kept: {error}"))?;
        }
        Ok(after)
    }

    /// The panel's lock: hold it while the panel or its plan is read and
    /// written.
    pub(crate) fn lock(&self, panel: &str) -> Result<std::fs::File, String> {
        if !valid_panel_id(panel) {
            return Err(format!(
                "{panel:?} is not a panel id: pass the id your brief gives"
            ));
        }
        let dir = self
            .check
            .work
            .join(crate::builder_briefs::BUILDER_BRIEFS_DIR)
            .join(panel);
        let locked = std::fs::create_dir_all(&dir).and_then(|()| {
            let file = std::fs::File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join(".lock"))?;
            file.lock().map(|()| file)
        });
        locked.map_err(|error| format!("the panel can't be locked: {error}"))
    }

    /// Write `assets` in the panel `panel`'s folder; what each held before
    /// (`None` where there was none), to put back.
    fn write_assets(&self, panel: &str, assets: &[(String, String)]) -> Result<Kept, String> {
        let folder = self.folder(panel);
        let mut kept = Vec::new();
        for (path, content) in assets {
            let file = folder.join(path);
            kept.push((file.clone(), std::fs::read(&file).ok()));
            let written = write_atomic(&file, content.as_bytes());
            if let Err(error) = written {
                self.put_back(panel, kept);
                return Err(format!("{path} can't be written: {error}"));
            }
        }
        Ok(kept)
    }

    /// Put back the assets `kept` says the panel `panel`'s folder held.
    fn put_back(&self, panel: &str, kept: Kept) {
        for (file, held) in kept.into_iter().rev() {
            let restored = match held {
                Some(bytes) => write_atomic(&file, &bytes),
                None => std::fs::remove_file(&file),
            };
            if let Err(error) = restored {
                let file = file.display();
                tracing::warn!(%error, %panel, %file, "a panel asset was not put back");
            }
        }
    }

    /// The asset `path` of the panel `panel` as its folder holds it.
    pub(crate) fn asset(&self, panel: &str, path: &str) -> Option<String> {
        std::fs::read_to_string(self.folder(panel).join(path)).ok()
    }
}

/// What a whole-panel edit is told while the panel's sections are built.
pub(crate) const BUILDING: &str = "The panel's sections are being built: pass your \"section\", \
    or, once they are done, call polywright__panel_assemble first.";

/// How a split or tabs is added: a container with fewer children than it
/// takes is always an error, so it goes in with its children.
pub(crate) const CONTAINER_HINT: &str = "Hint: add the container with its children in one \
    panel_add_node: {\"kind\":\"split\",\"children\":[{...},{...}]}";

/// Whether one of the `brought` errors of `changed` is a bad-children one
/// on a split or tabs.
fn container_error(changed: &Value, after: &Report, brought: &[String]) -> bool {
    after.errors.iter().any(|d| {
        let parent = d.pointer.strip_suffix("/children").unwrap_or(&d.pointer);
        let kind = changed
            .pointer(parent)
            .and_then(|node| node["kind"].as_str());
        d.code == Code::BadChildren
            && matches!(kind, Some("split" | "tabs"))
            && brought.contains(&said(changed, d))
    })
}

/// The scope `section` names in `plan`: none for none.
pub(crate) fn scoped<'a>(
    plan: Option<&'a Plan>,
    section: Option<&str>,
) -> Result<Option<Scope<'a>>, String> {
    let Some(section) = section else {
        return Ok(None);
    };
    let Some(plan) = plan else {
        return Err(
            "This panel has no sections plan, so you are not a section builder: end \
             your turn now without changes."
                .to_string(),
        );
    };
    Ok(Some(Scope {
        section: plan.section(section)?,
        plan,
    }))
}

/// A diagnostic of `doc` in words a builder acts on: its code, what it
/// is on (by id), what is wrong and the hint.
pub(crate) fn said(doc: &Value, diagnostic: &Diagnostic) -> String {
    let on = panel_doc::name_of(doc, &diagnostic.pointer);
    let hint = diagnostic
        .hint
        .as_ref()
        .map(|hint| format!(" ({hint})"))
        .unwrap_or_default();
    format!(
        "- {} on {on}: {}{hint}",
        diagnostic.code, diagnostic.message
    )
}

/// Whether `diagnostic` of `doc` is on what `section` owns: an element,
/// node or pipe end of its, by id (any diagnostic, with no section).
pub(crate) fn in_section(doc: &Value, diagnostic: &Diagnostic, section: Option<&str>) -> bool {
    let ids = panel_doc::subject_of(doc, &diagnostic.pointer).ids;
    section.is_none_or(|section| ids.iter().any(|id| owns(section, id)))
}

/// The errors of `after` (on `changed`) that `before` (on `doc`) didn't
/// have, in words: counted, so one more of an error the panel had is new.
pub(crate) fn brought(
    doc: &Value,
    before: &Report,
    changed: &Value,
    after: &Report,
) -> Vec<String> {
    let mut had: BTreeMap<String, usize> = BTreeMap::new();
    for line in before.errors.iter().map(|d| said(doc, d)) {
        *had.entry(line).or_default() += 1;
    }
    let now = after.errors.iter().map(|d| said(changed, d));
    now.filter(|line| {
        let left = had.entry(line.clone()).or_default();
        let new = *left == 0;
        *left = left.saturating_sub(1);
        new
    })
    .collect()
}

/// The outline of `doc` (within `section` when one is given) and its
/// problems as `report` says, for an answer.
pub(crate) fn answer(doc: &Value, report: &Report, section: Option<&str>) -> String {
    let outline = panel_doc::outline(doc, &|id: &str| section.is_none_or(|s| owns(s, id)));
    let listed = |diagnostics: &[Diagnostic]| -> Vec<String> {
        let all: Vec<String> = diagnostics
            .iter()
            .filter(|d| in_section(doc, d, section))
            .map(|d| said(doc, d))
            .collect();
        let mut shown: Vec<String> = all.iter().take(MAX_LISTED).cloned().collect();
        if all.len() > MAX_LISTED {
            shown.push(format!("- and {} more", all.len() - MAX_LISTED));
        }
        shown
    };
    let mut text = outline;
    let errors = listed(&report.errors);
    let warnings = listed(&report.warnings);
    match errors.is_empty() {
        true => text.push_str("\nNo errors."),
        false => text.push_str(&format!("\nErrors to fix:\n{}", errors.join("\n"))),
    }
    if !warnings.is_empty() {
        text.push_str(&format!("\nWarnings:\n{}", warnings.join("\n")));
    }
    text
}

#[cfg(test)]
mod tests;
