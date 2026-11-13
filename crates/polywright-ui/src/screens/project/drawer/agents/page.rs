//! What an open row of the Agents tree shows, for someone who is not
//! technical: what the agent was asked, what it is doing while it works,
//! what it did in words, what its own check found, what the task's run
//! made, and, behind a closed Details, its answer as written and, once it
//! has finished, the end of its log.
//!
//! ```text
//! What it was asked     (the task's own run)
//! Tidy the release notes
//! What it is doing      (while it works: the end of its log)
//! What it did
//! [Its own check failed]
//! The report, as Markdown...
//! Show more
//! Findings
//! notes.md: It stops mid-line.
//! Fix: Finish the last line.
//! Made                  (the task's own run)
//! [thumb] art/cover.png
//!         Not kept
//! > Details
//! ```
//!
//! The answer is read once, when it arrives ([`ReadDetail`]), in
//! `polywright-core` ([`polywright_core::report::answer::read`]): a report shows its Markdown and its
//! fields through the task's own report view ([`report::show_with`]), any
//! other JSON as labelled fields, and text as Markdown.

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use eframe::egui::{self, Sense, TextureHandle, Ui, vec2};
use polywright_core::Command;
use polywright_core::agents::{AgentNode, AgentTree};
use polywright_core::project_file::PictureLoad;
use polywright_core::report::answer::{Answer, Read, Shown};
use polywright_core::report::{TaskReport, Verdict};
use polywright_core::task::TaskRecord;

use super::{CUT, Draw, NO_OUTPUT, SHOW_LESS, SHOW_MORE};
use crate::model::task_agents::{AgentKey, ReadDetail};
use crate::screens::project::drawer::report;
use crate::screens::project::drawer::tasks::file_line;
use crate::theme::{Text, Tone, colors, space};
use crate::views::attachments::{self, icon_for};
use crate::views::landing::{Standing, standing};
use crate::views::messages::{code_block, markdown_headed};
use crate::widgets::{disclosure, hand, tag, text_link};

/// The heading over what the task's own run was asked to do.
pub(crate) const ASKED: &str = "What it was asked";

/// The heading over the end of a working agent's log.
pub(crate) const DOING: &str = "What it is doing";

/// The heading over what an agent did, in words.
pub(crate) const DID: &str = "What it did";

/// The heading over the files the task's run handed back.
pub(crate) const MADE: &str = "Made";

/// The disclosure over an agent's answer as written and its log.
pub(crate) const DETAILS: &str = "Details";

/// The heading over the answer as written, inside Details.
pub(crate) const ANSWER: &str = "Answer";

/// The heading over the end of a finished agent's log, inside Details,
/// when it has one.
pub(crate) const LOG: &str = "Log";

/// What an answer that is plainly JSON but cannot be read says in its
/// place.
pub(crate) const UNREAD_ANSWER: &str = "Its answer can't be shown in words. It is under Details.";

/// Why a file the run made is not in the project: the task failed, was
/// stopped or thrown away, or its landing was undone.
pub(crate) const NOT_KEPT: &str = "Not kept";

/// Why a file the run made is not in the project: its changes have not
/// landed yet.
pub(crate) const NOT_YET: &str = "Not in the project yet";

/// Why a file the run made is not in the project: the changes landed
/// without it, as a part the backend holds.
pub(crate) const NOT_IN_PROJECT: &str = "Not in the project";

/// What a picture that could not be decoded says.
pub(crate) const NO_PREVIEW: &str = "Can't be shown";

/// The side of a file's preview.
pub(crate) const THUMB: f32 = 40.0;

/// The most characters of a path a Made row shows, beside its preview.
const MADE_CHARS: usize = 34;

/// The tallest the log grows before it scrolls.
const LOG_HEIGHT: f32 = 160.0;

/// Whether `node` is the task's own run: the run the task names, or the
/// first of the tree's roots when it names none.
pub(crate) fn is_the_task_s(record: &TaskRecord, tree: &AgentTree, node: &AgentNode) -> bool {
    match &record.run_id {
        Some(run) => *run == node.run,
        None => tree
            .roots()
            .first()
            .is_some_and(|root| root.run == node.run),
    }
}

/// What the task asked of its own run, when its row does not already say
/// it: the task's title, or the first line of its instructions when it
/// has none.
pub(crate) fn asked(record: &TaskRecord, node: &AgentNode) -> Option<String> {
    let title = record.title.trim();
    let line = match title.is_empty() {
        false => title,
        true => record
            .instructions
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())?,
    };
    (!line.eq_ignore_ascii_case(node.label.trim())).then(|| line.to_string())
}

/// Whether a file the run made is in the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kept {
    /// It landed: it opens.
    InProject,
    /// It is not there, for this reason.
    Away(&'static str),
}

/// A file the task's run handed back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Made {
    /// Where the run wrote it, relative to the project.
    pub(crate) path: String,
    /// Its mime type.
    pub(crate) mime: String,
    /// Its bytes' SHA-256, when the run said it.
    pub(crate) sha256: Option<String>,
    /// Whether it is in the project.
    pub(crate) kept: Kept,
}

/// What a task's run made, as last read, and what it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MadeList {
    /// Where the task stood, and a hash of its outputs' paths and hashes,
    /// its landed files, its open conflicts and what it changed.
    key: (Standing, u64),
    /// The files.
    made: Vec<Made>,
}

/// What `record`'s Made list is read from, for [`MadeList`]: where it
/// stands, and a hash of everything [`made`] reads, taken without
/// allocating.
pub(crate) fn made_key(record: &TaskRecord) -> (Standing, u64) {
    let mut hasher = DefaultHasher::new();
    if let Some(result) = &record.result {
        for output in &result.outputs {
            (&output.path, &output.mime, &output.sha256).hash(&mut hasher);
        }
        for file in &result.changed_files {
            file.path.hash(&mut hasher);
        }
    }
    if let Some(landing) = &record.landing {
        landing.files.hash(&mut hasher);
    }
    for conflict in record.open_conflicts() {
        conflict.path.hash(&mut hasher);
    }
    (standing(record), hasher.finish())
}

/// The files `record`'s run handed back, once each, and whether each is in
/// the project, by where the task's changes stand ([`standing`]). What
/// changed in the project is the task's Result's to list.
pub(crate) fn made(record: &TaskRecord) -> Vec<Made> {
    let Some(result) = &record.result else {
        return Vec::new();
    };
    let standing = standing(record);
    let mut seen = BTreeSet::new();
    result
        .outputs
        .iter()
        .filter(|output| !output.path.is_empty() && seen.insert(output.path.clone()))
        .map(|output| Made {
            path: output.path.clone(),
            mime: output.mime.clone(),
            sha256: output.sha256.clone(),
            kept: kept(record, standing, &output.path),
        })
        .collect()
}

/// Whether the file at `path` that `record`'s run made is in the project,
/// its task standing as `standing`.
fn kept(record: &TaskRecord, standing: Standing, path: &str) -> Kept {
    // A file that did not merge is not in the project until it settles.
    let open = record
        .open_conflicts()
        .iter()
        .any(|conflict| conflict.path == path);
    let landed = !open
        && record
            .landing
            .as_ref()
            .is_some_and(|landing| landing.files.iter().any(|file| file == path));
    let applied = record
        .result
        .as_ref()
        .is_some_and(|result| result.changed_files.iter().any(|file| file.path == path));
    match standing {
        Standing::Landed(_) | Standing::Resolving(_) | Standing::NeedsYou(_) if landed => {
            Kept::InProject
        }
        Standing::Applied if applied => Kept::InProject,
        Standing::Working | Standing::Landing | Standing::Resolving(_) | Standing::NeedsYou(_) => {
            Kept::Away(NOT_YET)
        }
        Standing::Landed(_) | Standing::NoFiles | Standing::Applied => Kept::Away(NOT_IN_PROJECT),
        _ => Kept::Away(NOT_KEPT),
    }
}

/// A heading inside an open row: a caption, with room above it.
fn heading(ui: &mut Ui, label: &str) {
    ui.add_space(space::S12);
    first_heading(ui, label);
}

/// The first heading of an open row, with no room above it.
fn first_heading(ui: &mut Ui, label: &str) {
    let p = colors(ui);
    ui.label(Text::Caption.color(label, p.text_tertiary));
    ui.add_space(space::S4);
}

/// What an open row shows once its agent's detail is read.
pub(super) fn loaded(
    ui: &mut Ui,
    draw: &mut Draw<'_, '_>,
    key: &AgentKey,
    node: &AgentNode,
    read: &ReadDetail,
) {
    let p = colors(ui);
    let own = is_the_task_s(draw.record, draw.tree, node);
    let working = !node.state.is_terminal();
    let mut first = true;
    let mut head = |ui: &mut Ui, label: &str| match std::mem::take(&mut first) {
        true => first_heading(ui, label),
        false => heading(ui, label),
    };
    if let Some(asked) = own.then(|| asked(draw.record, node)).flatten() {
        head(ui, ASKED);
        ui.add(egui::Label::new(Text::Callout.color(asked, p.text)).wrap());
    }
    if working && !read.tail.is_empty() {
        head(ui, DOING);
        log(ui, key, &read.tail);
    }
    head(ui, DID);
    match &read.read {
        Some(answer) => did(ui, &mut draw.tree_ui.more, key, answer, read),
        None => {
            ui.label(Text::Caption.color(NO_OUTPUT, p.text_tertiary));
        }
    }
    if read.detail.output_cut {
        ui.add_space(space::S4);
        ui.label(Text::Caption.color(CUT, p.text_tertiary));
    }
    if own {
        files(ui, draw);
    }
    let output = read
        .detail
        .output
        .as_deref()
        .filter(|output| !output.trim().is_empty());
    let finished_log = (!working && !read.tail.is_empty()).then_some(read.tail.as_str());
    details(ui, key, output, finished_log);
}

/// What the agent did, from its `answer` and the prose and fields `read`
/// worked out for it: the prose before any JSON, then a report's verdict,
/// its Markdown and its fields; other JSON as fields; text as Markdown.
/// Long ones are cut until Show more, which sits under what it shows more
/// of.
fn did(
    ui: &mut Ui,
    more: &mut BTreeSet<AgentKey>,
    key: &AgentKey,
    answer: &Read,
    read: &ReadDetail,
) {
    let whole = more.contains(key);
    if let Some(lead) = &answer.lead {
        markdown_headed(ui, lead, quiet_heading);
        ui.add_space(space::S8);
    }
    if let Answer::Report(TaskReport::Checked(checked)) = &answer.answer {
        let tone = match checked.verdict {
            Verdict::Pass => Tone::Success,
            Verdict::Fail => Tone::Danger,
        };
        ui.horizontal(|ui| tag(ui, checked.verdict.said(), tone));
        ui.add_space(space::S8);
    }
    if let Some(prose) = &read.prose {
        markdown_headed(ui, prose.shown(whole), quiet_heading);
        more_link(ui, more, key, prose.short.is_some());
    }
    if let Some(fields) = &read.fields {
        value(ui, fields.shown(whole));
        more_link(ui, more, key, fields.short.is_some());
    }
    match &answer.answer {
        Answer::Report(report) => report::show_with(ui, report, heading),
        Answer::Unread => {
            let p = colors(ui);
            ui.add(egui::Label::new(Text::Callout.color(UNREAD_ANSWER, p.text_secondary)).wrap());
        }
        Answer::Fields(_) | Answer::Text(_) => {}
    }
}

/// Show more under what was cut, or Show less once it shows whole; nothing
/// when nothing was cut.
fn more_link(ui: &mut Ui, more: &mut BTreeSet<AgentKey>, key: &AgentKey, cut: bool) {
    if !cut {
        return;
    }
    let whole = more.contains(key);
    let label = if whole { SHOW_LESS } else { SHOW_MORE };
    ui.add_space(space::S4);
    if text_link(ui, label, Text::Caption).clicked() {
        match whole {
            true => more.remove(key),
            false => more.insert(key.clone()),
        };
    }
}

/// How a heading in an agent's report is set: as strong body text at
/// every level, so a report's sections sit quietly inside the tree.
fn quiet_heading(_: u8) -> Text {
    Text::BodyStrong
}

/// A JSON value in words, as [`ReadDetail`] worked it out: text as a
/// wrapped line, a list an entry each, an object a labelled field each,
/// nested ones set in.
fn value(ui: &mut Ui, shown: &Shown) {
    let p = colors(ui);
    match shown {
        Shown::Text(text) => {
            ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
        }
        Shown::List(items) => {
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    ui.add_space(space::S4);
                }
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    ui.label(Text::Callout.color("•", p.text_tertiary));
                    ui.vertical(|ui| value(ui, item));
                });
            }
        }
        Shown::Fields(fields) => {
            for (at, field) in fields.iter().enumerate() {
                if at > 0 {
                    ui.add_space(space::S8);
                }
                let label = Text::Caption.color(&field.label, p.text_secondary);
                ui.add(egui::Label::new(label).wrap());
                match &field.value {
                    Shown::Text(_) => value(ui, &field.value),
                    nested => {
                        ui.add_space(space::S2);
                        ui.horizontal_top(|ui| {
                            ui.add_space(space::S12);
                            ui.vertical(|ui| value(ui, nested));
                        });
                    }
                }
            }
        }
    }
}

/// The files the task's run handed back, a row each: a preview, the path
/// (a link when it is in the project) and, when it is not or its picture
/// can't be shown, why. Nothing when it made none.
fn files(ui: &mut Ui, draw: &mut Draw<'_, '_>) {
    let task = draw.record.id.clone();
    let key = made_key(draw.record);
    // Taken out while its rows draw, which need the rest of `draw`.
    let list = match draw.tree_ui.made.remove(&task) {
        Some(list) if list.key == key => list,
        _ => MadeList {
            key,
            made: made(draw.record),
        },
    };
    if !list.made.is_empty() {
        heading(ui, MADE);
    }
    for (at, item) in list.made.iter().enumerate() {
        if at > 0 {
            ui.add_space(space::S8);
        }
        made_row(ui, draw, item);
    }
    draw.tree_ui.made.insert(task, list);
}

/// One file the run made: its preview, its path and why it is not in the
/// project or can't be shown, when so. A click on either opens a file in
/// the project.
fn made_row(ui: &mut Ui, draw: &mut Draw<'_, '_>, item: &Made) {
    let open = item.kept == Kept::InProject;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        let (preview, missed) = preview(ui, draw, item);
        let mut clicked = open && preview.clicked();
        let why = match item.kept {
            Kept::Away(why) => Some(why),
            Kept::InProject => missed.then_some(NO_PREVIEW),
        };
        // The path and why, centred beside the preview.
        let line = |text: Text| ui.fonts_mut(|fonts| fonts.row_height(&text.font()));
        let tall = line(Text::Mono) + why.map_or(0.0, |_| space::S2 + line(Text::Caption));
        ui.vertical(|ui| {
            ui.add_space(((THUMB - tall) / 2.0).max(0.0));
            ui.spacing_mut().item_spacing.y = space::S2;
            clicked |= file_line(ui, &item.path, open, MADE_CHARS);
            if let Some(why) = why {
                let p = colors(ui);
                ui.label(Text::Caption.color(why, p.text_tertiary));
            }
        });
        if clicked {
            draw.tree_ui.open_file = Some(item.path.clone());
        }
    });
}

/// What a picture the run made shows as.
enum Picture {
    /// Decoded.
    Shown(TextureHandle),
    /// Asked for, or not a picture PolyWright decodes.
    Waiting,
    /// It could not be read or decoded where its task stands now.
    Missed,
}

/// `item`'s preview: its picture once decoded, its icon otherwise. Whether
/// its picture could not be shown comes back too.
fn preview(ui: &mut Ui, draw: &mut Draw<'_, '_>, item: &Made) -> (egui::Response, bool) {
    // A link only when it opens; otherwise just a picture.
    let open = item.kept == Kept::InProject;
    let (sense, role) = match open {
        true => (Sense::click(), egui::Role::Button),
        false => (Sense::hover(), egui::Role::Image),
    };
    let (rect, response) = ui.allocate_exact_size(vec2(THUMB, THUMB), sense);
    let picture = match (&item.sha256, item.mime.starts_with("image/")) {
        (Some(sha256), true) => picture(ui, draw, sha256, item),
        _ => Picture::Waiting,
    };
    let missed = matches!(picture, Picture::Missed);
    match picture {
        Picture::Shown(texture) => attachments::thumbnail(ui, rect, &texture),
        Picture::Waiting | Picture::Missed => {
            let p = colors(ui);
            let icon = icon_for(Some(&item.mime), &item.path);
            attachments::tile(ui, rect, icon, p.text_secondary);
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, &item.path));
    let response = match open {
        true => hand(ui, response),
        false => response,
    };
    (response.on_hover_text(&item.path), missed)
}

/// The picture whose bytes hash to `sha256`, as the worker decodes it
/// from the kept bytes or the project's file. One it could not show is
/// asked for again once its task moves on, as its landing may have put
/// the file in place.
fn picture(ui: &Ui, draw: &mut Draw<'_, '_>, sha256: &str, item: &Made) -> Picture {
    let now = standing(draw.record);
    let loaded = draw.model.attachments.pictures.get(sha256);
    let missed = matches!(
        loaded,
        Some(Some(PictureLoad::Missing | PictureLoad::Failed(_)))
    );
    let asked = draw.tree_ui.pictures.insert(sha256.to_string(), now);
    match (missed, asked) {
        (true, Some(then)) if then == now => return Picture::Missed,
        (true, _) => {
            draw.out.outbox.push(Command::LoadAttachmentPicture {
                sha256: sha256.to_string(),
                path: item.path.clone(),
            });
            return Picture::Waiting;
        }
        (false, _) => {}
    }
    let key = (sha256, item.mime.as_str(), item.path.as_str());
    match attachments::texture(ui.ctx(), draw.model, draw.pictures, draw.out, key) {
        Some(texture) => Picture::Shown(texture),
        None => Picture::Waiting,
    }
}

/// The end of a log, in a box that follows new lines unless scrolled up.
fn log(ui: &mut Ui, key: &AgentKey, tail: &str) {
    let p = colors(ui);
    egui::ScrollArea::vertical()
        .id_salt(("polywright-agent-log", key))
        .max_height(LOG_HEIGHT)
        .stick_to_bottom(true)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let text = Text::MonoSmall.color(tail, p.text_secondary);
            ui.add(egui::Label::new(text).wrap());
        });
}

/// The answer exactly as written and, once the agent has finished, the
/// end of its log, behind a closed Details; nothing when there is
/// neither. The log has no heading when there is none.
fn details(ui: &mut Ui, key: &AgentKey, output: Option<&str>, finished_log: Option<&str>) {
    if output.is_none() && finished_log.is_none() {
        return;
    }
    ui.add_space(space::S12);
    ui.push_id(("polywright-agent-details", key), |ui| {
        disclosure(ui, DETAILS, |ui| {
            let p = colors(ui);
            if let Some(output) = output {
                ui.add_space(space::S4);
                ui.label(Text::Caption.color(ANSWER, p.text_tertiary));
                ui.add_space(space::S4);
                code_block(ui, output);
            }
            if let Some(tail) = finished_log {
                heading(ui, LOG);
                log(ui, key, tail);
            }
        });
    });
}

#[cfg(test)]
mod tests;
