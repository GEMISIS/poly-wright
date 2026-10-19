//! The About dialog: the mark, the name, the version and build, who made
//! it, the licences, and three ways onward: report a bug, the repository,
//! and the version line copied for a bug report. It opens from PolyWright >
//! About PolyWright on macOS and Help > About PolyWright elsewhere. It
//! closes the way the platform's windows do, with the close control of
//! [`dialog_close`] (the traffic lights on macOS), and with Escape or a click
//! outside.

use eframe::egui::{self, Id, Margin, OpenUrl, Ui};

use crate::icons;
use crate::menu::REPOSITORY_URL;
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{Button, Size, dialog_close};

/// The dialog's width, in points.
pub(crate) const WIDTH: f32 = 420.0;

/// The line under the name.
pub(crate) const TAGLINE: &str =
    "An agentic environment that builds the workspace around your product.";

/// The licence line.
pub(crate) const LICENSE: &str = "MIT License";

/// The fonts' credit.
pub(crate) const FONTS: &str = "Fonts: Inter and JetBrains Mono (SIL Open Font License)";

/// What the close control is called.
pub(crate) const CLOSE: &str = "Close About";

/// What the copy button says.
pub(crate) const COPY: &str = "Copy version info";

/// What the copy button says once it has copied.
pub(crate) const COPIED: &str = "Copied";

/// The version, from the package.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The commit this build was made from, when the build said.
pub(crate) const COMMIT: Option<&str> = option_env!("POLYWRIGHT_COMMIT");

/// The About dialog's state, while it is open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct About {
    /// Whether the version line was copied, which the button says.
    pub(crate) copied: bool,
}

/// The authors from a package's `authors` field, such as `Ada Lovelace
/// <ada@example.com>`, with their email addresses left out: `Ada Lovelace`.
/// Cargo joins several authors with colons.
pub(crate) fn authors(raw: &str) -> String {
    let names: Vec<&str> = raw
        .split(':')
        .map(|author| author.split('<').next().unwrap_or_default().trim())
        .filter(|name| !name.is_empty())
        .collect();
    match names.as_slice() {
        [] => "the PolyWright authors".to_string(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Which build this is: the commit's short hash, or `development build`.
pub(crate) fn build_label(commit: Option<&str>) -> String {
    match commit.map(str::trim).filter(|commit| !commit.is_empty()) {
        Some(commit) => commit.chars().take(7).collect(),
        None => "development build".to_string(),
    }
}

/// An operating system's name as people say it.
pub(crate) fn os_name(os: &str) -> &str {
    match os {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

/// The version line for a bug report, such as `PolyWright 0.1.0 (macOS
/// aarch64, development build)`.
pub(crate) fn version_info(os: &str, arch: &str, commit: Option<&str>) -> String {
    format!(
        "{} {VERSION} ({} {arch}, {})",
        crate::APP_NAME,
        os_name(os),
        build_label(commit)
    )
}

/// Show the dialog while `open` holds it. Closing it clears `open`.
/// Returns whether Report a Bug was chosen, which closes it too.
pub(crate) fn show(ui: &Ui, open: &mut Option<About>) -> bool {
    let Some(mut about) = *open else {
        return false;
    };
    let mut report = false;
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin::same(space::S32 as i8));
    let response = egui::Modal::new(Id::unique("polywright-about"))
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            report = contents(ui, &mut about);
            // The dialog is its contents and the frame's margin around them.
            let dialog = ui.min_rect().expand(space::S32);
            dialog_close(ui, dialog, CLOSE).clicked()
        });
    let closed = response.inner || response.should_close() || report;
    *open = (!closed).then_some(about);
    report
}

/// The dialog's contents, centered. Returns whether Report a Bug was
/// chosen.
fn contents(ui: &mut Ui, about: &mut About) -> bool {
    let p = colors(ui);
    let width = WIDTH - 2.0 * space::S32;
    ui.set_width(width);
    ui.vertical_centered(|ui| {
        icons::logo(ui, 64.0);
        ui.add_space(space::S16);
        ui.label(Text::Title.color(crate::APP_NAME, p.text));
        ui.add_space(space::S4);
        let version = format!("Version {VERSION} ({})", build_label(COMMIT));
        ui.label(Text::Mono.color(version, p.text_tertiary));
        ui.add_space(space::S16);
        ui.add(egui::Label::new(Text::Body.color(TAGLINE, p.text_secondary)).wrap());
        ui.add_space(space::S20);
        let made_by = format!("Made by {}", authors(env!("CARGO_PKG_AUTHORS")));
        ui.label(Text::Callout.color(made_by, p.text_secondary));
        ui.add_space(space::S4);
        ui.label(Text::Caption.color(LICENSE, p.text_tertiary));
        ui.add(egui::Label::new(Text::Caption.color(FONTS, p.text_tertiary)).wrap());
        ui.add_space(space::S24);
    });
    buttons(ui, about)
}

/// Report a Bug, GitHub, and Copy version info, in a row. Returns whether
/// Report a Bug was chosen.
fn buttons(ui: &mut Ui, about: &mut About) -> bool {
    ui.vertical_centered(|ui| {
        let report = Button::primary("Report a Bug")
            .icon(icons::Icon::Bug)
            .fill_width();
        let chosen = report.show(ui).clicked();
        ui.add_space(space::S8);
        ui.columns(2, |columns| {
            let github = Button::secondary("GitHub")
                .icon(icons::Icon::External)
                .size(Size::Regular)
                .fill_width();
            if github.show(&mut columns[0]).clicked() {
                columns[0].ctx().open_url(OpenUrl::new_tab(REPOSITORY_URL));
            }
            let label = if about.copied { COPIED } else { COPY };
            let copy = Button::ghost(label).fill_width();
            let column = &mut columns[1];
            if copy.show(column).clicked() {
                let info = version_info(crate::debug::OS, crate::debug::ARCH, COMMIT);
                column.ctx().copy_text(info);
                about.copied = true;
            }
        });
        chosen
    })
    .inner
}
