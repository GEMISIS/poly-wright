//! Drawing the "Report a problem" dialog: its header, the form and the
//! checklist, the progress while the report is made, the result, and the
//! footer with its actions.

use eframe::egui::{
    self, Align, Id, Layout, Margin, OpenUrl, Response, ScrollArea, Stroke, Ui, vec2,
};
use polywright_core::Command;
use polywright_core::diagnostics::{BundleItemKind, BundleResult, issue_url};
use polywright_core::launcher::LauncherCommand;

use super::{
    CLOSE, COPIED, COPY_SUMMARY, CREATE, FILE_ON_GITHUB, OPEN_ISSUE, Report, Row, Stage, TITLE,
    WIDTH, filing, scale_text, size_text,
};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{
    Button, CardOpts, CloseStyle, Confirm, Size, card, checkbox, confirm_popover, dialog_close,
    disclosure, section_label, skeleton, spinner, text_area, text_field,
};

/// What the description's field suggests.
pub(crate) const DESCRIBE: &str =
    "What were you doing, what did you expect, and what happened instead?";

/// What the title's field suggests.
pub(crate) const TITLE_HINT: &str = "A short summary, like “Crash when opening a project”";

/// The note in Details about where issues go.
pub(crate) const PRIVATE_NOTE: &str = "PolyWright’s GitHub repository is private for now, so \
    only collaborators can open its issues. If the issue page won’t open for you, send the \
    report to whoever invited you to try PolyWright.";

/// The note in Details about redaction.
pub(crate) const REDACTION_NOTE: &str = "Every file is checked before it’s saved: API keys, \
    tokens and passwords are replaced with [redacted], and your home folder is written as ~. \
    Nothing is read from your system’s password storage.";

/// What the conversations' card says before its rows.
pub(crate) const CONVERSATIONS_NOTE: &str =
    "Never included unless you choose one, and each asks you to confirm first.";

/// What the confirmation asks before a conversation goes in.
pub(crate) const CONFIRM_TITLE: &str = "Include this conversation?";

/// What the confirmation says.
pub(crate) const CONFIRM_BODY: &str = "Everything you and the Project Agent wrote in it goes \
    into the report. Keys are removed; the rest is included as written.";

/// What the confirmation's button says.
pub(crate) const INCLUDE: &str = "Include";

/// How far a row's detail is indented, to line up with its label.
const INDENT: f32 = 24.0;

/// What the dialog asks for this frame: of the launcher, and of the
/// project's service.
pub(crate) struct Outs<'a> {
    /// Commands for the launcher.
    pub(crate) launcher: &'a mut Vec<LauncherCommand>,
    /// Commands for the project's service: filing the report.
    pub(crate) commands: &'a mut Vec<Command>,
}

/// Show the dialog while `open` holds it, queueing what it asks on `out`.
/// Closing it clears `open`.
pub(crate) fn show(ui: &Ui, open: &mut Option<Report>, out: &mut Outs<'_>) {
    let Some(report) = open.as_mut() else {
        return;
    };
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow);
    let mut close = false;
    let response = egui::Modal::new(Id::unique("polywright-report"))
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            let width = WIDTH.min(ui.ctx().content_rect().width() - space::S24);
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            let room = ui.ctx().content_rect().height() - 2.0 * space::S24;
            let top = ui.min_rect().top();
            header(ui, &report.stage);
            let header_height = ui.min_rect().bottom() - top;
            let body_height = (room - header_height - FOOTER_HEIGHT).max(160.0);
            let scrolled = ScrollArea::vertical()
                .id_salt("polywright-report-body")
                .max_height(body_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: space::S32 as i8,
                            right: space::S32 as i8,
                            top: 0,
                            bottom: space::S24 as i8,
                        })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = space::S4;
                            body(ui, report, out);
                        });
                });
            // Once the body scrolls under the header, a hairline keeps them
            // apart.
            let under = scrolled.state.clamped_offset().y.min(1.0);
            let edge = scrolled.inner_rect;
            ui.painter().hline(
                edge.x_range(),
                edge.top(),
                Stroke::new(1.0, colors(ui).hairline.gamma_multiply(under)),
            );
            close = footer(ui, report, out);
            close |= dialog_close(ui, ui.min_rect(), CLOSE).clicked();
        });
    if close || response.should_close() {
        *open = None;
    }
}

/// About how tall the footer is, to leave it room under the body.
const FOOTER_HEIGHT: f32 = 76.0;

/// The icon in a soft tile of `tone`, `side` points square.
pub(crate) fn tile(ui: &mut Ui, icon: Icon, tone: Tone, side: f32) {
    let p = colors(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, radius::CONTROL + 2, p.tone_subtle(tone));
    let glyph = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(side * 0.5));
    icons::paint(ui.painter(), glyph, icon, p.tone(tone));
}

/// The title, beside the bug in a tile, clear of the close control.
fn header(ui: &mut Ui, stage: &Stage) {
    let p = colors(ui);
    let style = CloseStyle::for_os(ui.ctx().os());
    let top = if style.leading() {
        style.reach() + space::S12
    } else {
        space::S24
    };
    let subtitle = match stage {
        Stage::Choosing | Stage::Failed(_) => {
            "Choose what goes in. Nothing leaves your computer until you open the issue."
        }
        Stage::Building => "Gathering what you chose, and removing anything secret.",
        Stage::Done(_) => "Saved on your computer, ready to attach to an issue.",
        Stage::Review(_) => "Check exactly what will be filed before it’s sent.",
        Stage::Filing(_) => "Filing it on GitHub with your task runner’s GitHub tools.",
        Stage::Filed(_) => "Filed on GitHub.",
    };
    egui::Frame::NONE
        .inner_margin(Margin {
            left: space::S32 as i8,
            right: space::S32 as i8,
            top: top as i8,
            bottom: space::S20 as i8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                tile(ui, Icon::Bug, Tone::Accent, 40.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.label(Text::Title.color(TITLE, p.text));
                    ui.add(
                        egui::Label::new(Text::Callout.color(subtitle, p.text_secondary)).wrap(),
                    );
                });
            });
        });
}

/// The body for where the dialog stands.
fn body(ui: &mut Ui, report: &mut Report, out: &mut Outs<'_>) {
    match &report.stage {
        Stage::Choosing => choosing(ui, report),
        Stage::Failed(message) => {
            failure(ui, message);
            ui.add_space(space::S20);
            choosing(ui, report);
        }
        Stage::Building => building(ui, report),
        Stage::Done(result) => {
            let result = result.clone();
            if let Some(note) = report.note.clone() {
                filing::fallback_note(ui, &note);
                ui.add_space(space::S16);
            }
            done(ui, report, &result, out.launcher);
        }
        Stage::Review(_) => filing::review(ui, report),
        Stage::Filing(_) => filing::filing(ui),
        Stage::Filed(url) => {
            let url = url.clone();
            filing::filed(ui, &url);
        }
    }
}

/// A field's label, with a quiet note after it.
fn field_label(ui: &mut Ui, label: &str, note: Option<&str>) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        ui.label(Text::BodyStrong.color(label, p.text));
        if let Some(note) = note {
            ui.label(Text::Callout.color(note, p.text_tertiary));
        }
    });
}

/// The form: what happened, the title, and what goes in.
fn choosing(ui: &mut Ui, report: &mut Report) {
    field_label(ui, "What happened?", None);
    ui.add_space(space::S4);
    text_area(
        ui,
        &mut report.description,
        "What happened?",
        DESCRIBE,
        3,
        8,
    );
    ui.add_space(space::S16);
    field_label(ui, "Title", Some("optional"));
    ui.add_space(space::S4);
    text_field(ui, &mut report.title, "Title", TITLE_HINT);
    ui.add_space(space::S24);
    if report.proposed.is_some() {
        filing::conversation_banner(ui, report);
        ui.add_space(space::S20);
    }
    checklist(ui, report);
    ui.add_space(space::S16);
    details(ui, None);
}

/// Why the last try failed, above the form.
fn failure(ui: &mut Ui, message: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.danger_subtle)
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                icons::show(ui, Icon::Close, 16.0, p.danger);
                ui.vertical(|ui| {
                    ui.label(Text::BodyStrong.color("Couldn’t create the report", p.danger));
                    ui.add(egui::Label::new(Text::Callout.color(message, p.text_secondary)).wrap());
                });
            });
        });
}

/// The "What to include" checklist: what PolyWright keeps, then recent
/// tasks' runs, then conversations in their warning card.
fn checklist(ui: &mut Ui, report: &mut Report) {
    let p = colors(ui);
    let total = report.chosen_bytes();
    let Some(rows) = report.rows.as_mut() else {
        section_label(ui, "What to include");
        ui.add_space(space::S8);
        for _ in 0..4 {
            skeleton(ui, vec2(ui.available_width(), 18.0));
            ui.add_space(space::S8);
        }
        return;
    };
    ui.horizontal(|ui| {
        section_label(ui, "What to include");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let note = format!("About {}", size_text(total));
            ui.label(Text::Caption.color(note, p.text_tertiary));
        });
    });
    ui.add_space(space::S8);
    let kind_of = |row: &Row| match row.item.kind {
        BundleItemKind::Run { .. } => 1,
        BundleItemKind::Conversation { .. } => 2,
        _ => 0,
    };
    let group = |kind: usize| -> Vec<usize> {
        rows.iter()
            .enumerate()
            .filter(|(_, row)| kind_of(row) == kind)
            .map(|(index, _)| index)
            .collect()
    };
    let (own, runs, conversations) = (group(0), group(1), group(2));
    let confirming = &mut report.confirming;
    card(ui, plain_card(), |ui| {
        rows_in(ui, rows, &own, confirming);
    });
    if !runs.is_empty() {
        ui.add_space(space::S20);
        section_label(ui, "Recent tasks");
        ui.add_space(space::S8);
        card(ui, plain_card(), |ui| {
            rows_in(ui, rows, &runs, confirming);
        });
    }
    if !conversations.is_empty() {
        ui.add_space(space::S20);
        section_label(ui, "Conversations");
        ui.add_space(space::S8);
        egui::Frame::NONE
            .fill(p.warning_subtle)
            .stroke(Stroke::new(1.0, p.warning.gamma_multiply(0.45)))
            .corner_radius(radius::CARD)
            .inner_margin(Margin::same(space::S8 as i8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add_space(space::S8);
                    ui.spacing_mut().item_spacing.x = space::S8;
                    icons::show(ui, Icon::Warning, 16.0, p.warning);
                    let note = Text::Callout.color(CONVERSATIONS_NOTE, p.tone(Tone::Warning));
                    ui.add(egui::Label::new(note).wrap());
                });
                ui.add_space(space::S4);
                rows_in(ui, rows, &conversations, confirming);
            });
    }
}

/// A card that holds checklist rows.
pub(crate) fn plain_card() -> CardOpts<'static> {
    CardOpts {
        padding: space::S8,
        ..CardOpts::default()
    }
}

/// The rows at `indices`, a hairline between each, with the confirmation
/// for a conversation the user asked to include.
fn rows_in(ui: &mut Ui, rows: &mut [Row], indices: &[usize], confirming: &mut Option<usize>) {
    let p = colors(ui);
    for (place, &index) in indices.iter().enumerate() {
        if place > 0 {
            let rect = ui.available_rect_before_wrap();
            ui.painter().hline(
                rect.x_range().shrink(space::S8),
                rect.top(),
                Stroke::new(1.0, p.hairline),
            );
        }
        let anchor = row(ui, &mut rows[index], index, confirming);
        if *confirming == Some(index) {
            let mut open = true;
            let confirm = Confirm {
                title: CONFIRM_TITLE,
                body: CONFIRM_BODY,
                confirm: INCLUDE,
                destructive: false,
            };
            if confirm_popover(&anchor, &mut open, confirm) == Some(true) {
                rows[index].chosen = true;
            }
            if !open {
                *confirming = None;
            }
        }
    }
}

/// One checklist row: the checkbox, its size, and what it holds. A
/// conversation asks for confirmation before it is chosen. Returns the
/// checkbox.
fn row(ui: &mut Ui, row: &mut Row, index: usize, confirming: &mut Option<usize>) -> Response {
    let p = colors(ui);
    let conversation = row.item.kind.is_conversation();
    let mut checked = row.chosen;
    let response = egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S8 as i8, space::S4 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let response = ui
                .horizontal(|ui| {
                    let response = checkbox(ui, &mut checked, &row.item.label);
                    if let Some(bytes) = row.item.size_bytes {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let size = Text::Caption.color(size_text(bytes), p.text_tertiary);
                            ui.label(size);
                        });
                    }
                    response
                })
                .inner;
            let (detail, color) = match (conversation, row.chosen) {
                (true, true) => (
                    "Included: what you and the Project Agent wrote goes in the report.",
                    p.tone(Tone::Warning),
                ),
                _ => (row.item.detail.as_str(), p.text_tertiary),
            };
            if !detail.is_empty() {
                ui.add_space(-space::S8);
                ui.horizontal(|ui| {
                    ui.add_space(INDENT);
                    ui.add(egui::Label::new(Text::Caption.color(detail, color)).wrap());
                });
            }
            response
        })
        .inner;
    if response.clicked() {
        if conversation && !row.chosen {
            *confirming = Some(index);
        } else {
            row.chosen = checked;
        }
    }
    response
}

/// The quiet notes about where issues go and how the report is redacted,
/// with the report's own path once there is one.
fn details(ui: &mut Ui, path: Option<&str>) {
    let p = colors(ui);
    disclosure(ui, "Details", |ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        if let Some(path) = path {
            ui.add(egui::Label::new(Text::MonoSmall.color(path, p.text_secondary)).wrap());
        }
        ui.add(egui::Label::new(Text::Caption.color(PRIVATE_NOTE, p.text_secondary)).wrap());
        ui.add(egui::Label::new(Text::Caption.color(REDACTION_NOTE, p.text_secondary)).wrap());
    });
}

/// The report being made: a spinner, and what is being gathered.
fn building(ui: &mut Ui, report: &Report) {
    let p = colors(ui);
    let chosen = report.chosen();
    ui.vertical_centered(|ui| {
        ui.add_space(space::S24);
        spinner(ui, 28.0);
        ui.add_space(space::S16);
        ui.label(Text::Headline.color("Creating your report…", p.text));
        ui.add_space(space::S4);
        let what = match chosen.len() {
            1 => "Gathering 1 item.".to_string(),
            n => format!("Gathering {n} items."),
        };
        let note = format!("{what} The task runner’s diagnostics can take a minute.");
        ui.add(egui::Label::new(Text::Callout.color(note, p.text_secondary)).wrap());
        ui.add_space(space::S24);
    });
    card(ui, plain_card(), |ui| {
        for row in &chosen {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.add_space(space::S8);
                icons::show(ui, Icon::Dot, 12.0, p.text_tertiary);
                ui.label(Text::Body.color(&row.item.label, p.text_secondary));
            });
            ui.add_space(space::S4);
        }
    });
}

/// What the file manager is called on this platform.
pub(crate) fn file_manager(os: egui::os::OperatingSystem) -> &'static str {
    match os {
        egui::os::OperatingSystem::Mac => "Show in Finder",
        egui::os::OperatingSystem::Windows => "Show in Explorer",
        _ => "Show in Files",
    }
}

/// The report is ready: where it is, and the ways onward.
fn done(
    ui: &mut Ui,
    report: &mut Report,
    result: &BundleResult,
    launcher: &mut Vec<LauncherCommand>,
) {
    let p = colors(ui);
    let name = result
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = result
        .path
        .parent()
        .and_then(|folder| folder.file_name())
        .map(|folder| folder.to_string_lossy().into_owned())
        .unwrap_or_default();
    ui.vertical_centered(|ui| {
        ui.add_space(space::S12);
        tile(ui, Icon::Check, Tone::Success, 48.0);
        ui.add_space(space::S16);
        ui.label(Text::Headline.color("Your report is ready", p.text));
        ui.add_space(space::S4);
        ui.label(Text::Callout.color(format!("Saved to {folder} as"), p.text_secondary));
        ui.add_space(space::S2);
        ui.label(Text::Mono.color(&name, p.text));
        ui.add_space(space::S24);
    });
    let issue = Button::primary(OPEN_ISSUE)
        .trailing_icon(Icon::External)
        .size(Size::Large)
        .fill_width();
    if issue.show(ui).clicked() {
        let url = issue_url(&report.issue_title(), &result.summary_markdown);
        ui.ctx().open_url(OpenUrl::new_tab(url));
        launcher.push(LauncherCommand::Reveal(result.path.clone()));
    }
    ui.add_space(space::S8);
    ui.columns(2, |columns| {
        let reveal = Button::secondary(file_manager(columns[0].ctx().os()))
            .icon(Icon::Folder)
            .fill_width();
        if reveal.show(&mut columns[0]).clicked() {
            launcher.push(LauncherCommand::Reveal(result.path.clone()));
        }
        let label = if report.copied { COPIED } else { COPY_SUMMARY };
        let copy = Button::ghost(label).fill_width();
        let column = &mut columns[1];
        if copy.show(column).clicked() {
            column.ctx().copy_text(result.summary_markdown.clone());
            report.copied = true;
        }
    });
    ui.add_space(space::S12);
    let hint = "The issue opens in your browser with your description and system info filled \
                in. Drag the report into it before you submit.";
    ui.add(egui::Label::new(Text::Caption.color(hint, p.text_tertiary)).wrap());
    ui.add_space(space::S20);
    section_label(ui, "In the report");
    ui.add_space(space::S8);
    card(ui, plain_card(), |ui| {
        for label in &result.included {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.add_space(space::S4);
                icons::show(ui, Icon::Check, 14.0, p.success);
                ui.add(egui::Label::new(Text::Callout.color(label, p.text)).truncate());
            });
            ui.add_space(space::S2);
        }
    });
    ui.add_space(space::S16);
    details(ui, Some(&result.path.display().to_string()));
}

/// The footer's actions. Returns whether the dialog should close.
fn footer(ui: &mut Ui, report: &mut Report, out: &mut Outs<'_>) -> bool {
    let p = colors(ui);
    let rect = ui.available_rect_before_wrap();
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, p.hairline));
    let mut close = false;
    egui::Frame::NONE
        .inner_margin(Margin {
            left: space::S32 as i8,
            right: space::S32 as i8,
            top: space::S16 as i8,
            bottom: space::S20 as i8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if matches!(
                    report.stage,
                    Stage::Choosing | Stage::Building | Stage::Failed(_)
                ) {
                    let note = match report.files_on_github() {
                        true => "You’ll see exactly what’s filed before it’s sent.",
                        false => "Saved to your Downloads folder. Nothing is uploaded.",
                    };
                    ui.label(Text::Caption.color(note, p.text_tertiary));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    close = actions(ui, report, out);
                });
            });
        });
    close
}

/// The footer's buttons, right to left. Returns whether one closes.
fn actions(ui: &mut Ui, report: &mut Report, out: &mut Outs<'_>) -> bool {
    match report.stage {
        Stage::Done(_) | Stage::Filed(_) => return Button::primary("Done").show(ui).clicked(),
        Stage::Review(_) | Stage::Filing(_) => return filing::actions(ui, report, out.commands),
        Stage::Choosing | Stage::Building | Stage::Failed(_) => {}
    }
    let label = match (&report.stage, report.files_on_github()) {
        (Stage::Failed(_), _) => "Try again",
        (_, true) => FILE_ON_GITHUB,
        (_, false) => CREATE,
    };
    let create = Button::primary(label)
        .loading(report.stage == Stage::Building)
        .enabled(report.can_create());
    if create.show(ui).clicked() {
        out.launcher
            .push(report.create(scale_text(ui.ctx().pixels_per_point())));
    }
    Button::ghost("Cancel").show(ui).clicked()
}
