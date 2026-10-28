//! The New project page: the Project Creator's first step, "Describe the
//! project", before the project exists. It asks for a name, shows where the
//! project goes (the projects folder by default, or a folder the user
//! picks), and takes a brief. Continue creates the folder through the
//! launcher; once the project opens, the brief starts the interview.
//!
//! The name is checked as it is typed, the way the launcher checks it, so a
//! name it would refuse never leaves the page. A folder that is already
//! there and holds files can only be known by the launcher, which says so,
//! and the page offers to open that folder instead.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Key, Layout, Ui};
use polywright_core::launcher::{LauncherCommand, LauncherSubject, PickPurpose};

use super::StartScreen;
use crate::format::truncate_middle;
use crate::icons::{self, Icon};
use crate::screens::creator::frame::{self, Bar, Heading, Part};
use crate::screens::creator::{NEW_NOTE, NEW_STEPS, NEW_TITLE};
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Button, CardOpts, Size, TextArea, card, text_field};

/// What the brief's field says while it is empty: one of these, a
/// different kind of project for each window (see [`brief_hint`]).
pub(crate) const BRIEF_HINTS: [&str; 6] = [
    "A weekly podcast about urban gardening, with show notes and a clip for each episode…",
    "A mystery novel set in 1920s Lisbon, drafted chapter by chapter with a cast list…",
    "A study of sleep and screen time in teenagers, from survey data to a written report…",
    "A small pixel-art puzzle game for the web, with hand-made levels and sprites…",
    "A ten-track instrumental album, from demos to mixed and mastered songs…",
    "A local-first planning app for small product teams, with a roadmap they can edit offline…",
];

/// The brief's example for `example`, which the window picks when it opens.
pub(crate) fn brief_hint(example: usize) -> &'static str {
    BRIEF_HINTS[example % BRIEF_HINTS.len()]
}

/// The line under the brief.
pub(crate) const BRIEF_HELP: &str =
    "What it is, who it’s for, and anything you already know. Plain words are best.";

/// What the footer says about the next step.
pub(crate) const NEXT: &str = "The creator will ask focused follow-ups next.";

/// What the location says before the launcher has said where projects go.
pub(crate) const FINDING: &str = "Finding your projects folder…";

/// The longest project name, in characters, as the launcher allows.
pub(crate) const MAX_NAME_CHARS: usize = 80;

/// Characters no folder name may hold on at least one system PolyWright
/// runs on, besides control characters.
const FORBIDDEN: &str = "/\\:*?\"<>|";

/// What the New project page holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct NewProjectDraft {
    /// The project's name.
    pub(crate) name: String,
    /// What the project is, in the user's words.
    pub(crate) brief: String,
    /// Which of [`BRIEF_HINTS`] the empty brief shows.
    pub(crate) example: usize,
    /// The folder the user picked to hold the project, instead of the
    /// projects folder.
    pub(crate) parent: Option<PathBuf>,
    /// Whether the user pressed Continue, so a missing name is worth saying.
    pub(crate) attempted: bool,
    /// Why the launcher refused to create it, in plain words.
    pub(crate) refusal: Option<String>,
    /// A folder already there that the user can open instead.
    pub(crate) open_instead: Option<PathBuf>,
    /// Whether the name field has had its first focus.
    pub(crate) focused: bool,
}

impl NewProjectDraft {
    /// The user picked `parent` to hold the project.
    pub(crate) fn located(&mut self, parent: PathBuf) {
        self.parent = Some(parent);
        self.refusal = None;
        self.open_instead = None;
    }

    /// The launcher refused to create it, or to show the picker.
    pub(crate) fn refused(&mut self, about: LauncherSubject, message: String) {
        self.open_instead = match about {
            LauncherSubject::NotEmpty(path) => Some(path),
            _ => None,
        };
        self.refusal = Some(message);
    }
}

/// What is wrong with `name` as a project's name, in plain words, if
/// anything: the launcher's own rules.
pub(crate) fn name_problem(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        Some("Give the project a name.")
    } else if name.chars().count() > MAX_NAME_CHARS {
        Some("Project names can be at most 80 characters.")
    } else if name
        .chars()
        .any(|c| c.is_control() || FORBIDDEN.contains(c))
    {
        Some("A project name can’t contain slashes or characters like : * ? \" < > |.")
    } else if name == "." || name.contains("..") {
        Some("A project name can’t be “.” or contain “..”.")
    } else {
        None
    }
}

/// The folder name for the project `name`: lower case, words joined by
/// hyphens, only letters, digits, `-`, `_` and `.`; the trimmed name when
/// nothing of it is left.
pub(crate) fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '_' || c == '.' {
            slug.push(c);
        } else if (c.is_whitespace() || c == '-') && !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        name.trim().to_string()
    } else {
        slug.to_string()
    }
}

/// Where the project goes: the folder holding it, and its own folder.
fn location(parent: &Path, name: &str) -> PathBuf {
    let folder = slug(name);
    if folder.is_empty() {
        parent.to_path_buf()
    } else {
        parent.join(folder)
    }
}

/// Draw the page in the Project Creator's frame, holding `draft`. Returns
/// whether the page stays: going back leaves it.
pub(crate) fn show(ui: &mut Ui, screen: &mut StartScreen, draft: &mut NewProjectDraft) -> bool {
    let out = frame::bar(
        ui,
        &Bar {
            here: "New project",
            status: "brief",
            tone: Tone::Success,
            working: false,
            aside: None,
        },
    );
    if out.back_clicked {
        return false;
    }
    frame::rail(ui, &NEW_STEPS, 0);
    let mut submit = false;
    frame::content(ui, true, true, &mut |ui, part| match part {
        Part::Footer => submit = footer(ui, screen, draft),
        Part::Body => {
            frame::heading(
                ui,
                &Heading {
                    tag: "baked into PolyWright",
                    tone: Tone::Accent,
                    title: NEW_TITLE,
                    subtitle: NEW_NOTE,
                },
            );
            form(ui, screen, draft, submit);
        }
    });
    true
}

/// What the form asks the page to do.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Action {
    /// Create the project in `parent`, in the folder `name`.
    Create(PathBuf, String),
    /// Open this folder instead.
    Open(PathBuf),
    /// Pick another folder to hold the project.
    Locate,
}

/// The brief card: name, location and brief, then Continue.
fn form(ui: &mut Ui, screen: &mut StartScreen, draft: &mut NewProjectDraft, mut submit: bool) {
    let parent_default = screen.projects_folder.clone();
    let mut action = None;
    let opts = CardOpts {
        padding: space::S24,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        let parent = draft.parent.clone().or(parent_default);
        submit |= name_field(ui, draft);
        ui.add_space(space::S20);
        if let Some(chosen) = location_row(ui, draft, parent.as_deref()) {
            action = Some(chosen);
        }
        ui.add_space(space::S20);
        frame::field_label(ui, "Project brief");
        let p = colors(ui);
        TextArea::new(&mut draft.brief, "Project brief")
            .placeholder(brief_hint(draft.example))
            .rows(4, 8)
            .show(ui);
        ui.add_space(space::S8);
        ui.add(egui::Label::new(Text::Caption.color(BRIEF_HELP, p.text_tertiary)).wrap());
        if submit && !screen.opening {
            draft.attempted = true;
            if let (None, Some(parent)) = (name_problem(&draft.name), parent) {
                action = Some(Action::Create(parent, slug(&draft.name)));
            }
        }
    });
    match action {
        Some(Action::Create(parent, name)) => {
            draft.refusal = None;
            draft.open_instead = None;
            screen.opening = true;
            screen
                .outbox
                .push(LauncherCommand::CreateProject { parent, name });
        }
        Some(Action::Open(path)) => screen.open(path),
        Some(Action::Locate) => screen
            .outbox
            .push(LauncherCommand::PickFolder(PickPurpose::NewProjectLocation)),
        None => {}
    }
}

/// The footer, pinned under the card: what comes next, and Continue.
/// Returns whether Continue was clicked.
fn footer(ui: &mut Ui, screen: &StartScreen, draft: &NewProjectDraft) -> bool {
    let parent = draft
        .parent
        .clone()
        .or_else(|| screen.projects_folder.clone());
    let p = colors(ui);
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(Text::Callout.color(NEXT, p.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = Button::primary("Continue")
                .trailing_icon(Icon::ArrowRight)
                .loading(screen.opening)
                .enabled(parent.is_some());
            clicked = button.show(ui).clicked();
        });
    });
    clicked
}

/// The name, focused when the page opens, with what is wrong with it.
/// Returns whether Enter was pressed in it, which continues.
fn name_field(ui: &mut Ui, draft: &mut NewProjectDraft) -> bool {
    frame::field_label(ui, "Name");
    let field = text_field(ui, &mut draft.name, "Project name", "Northstar");
    if !draft.focused {
        draft.focused = true;
        field.request_focus();
    }
    if field.changed() {
        // A refusal was about the old name.
        draft.refusal = None;
        draft.open_instead = None;
    }
    let problem = match name_problem(&draft.name) {
        Some(problem) if draft.attempted || !draft.name.trim().is_empty() => Some(problem),
        _ => None,
    };
    if let Some(problem) = problem {
        ui.add_space(space::S8);
        frame::problem(ui, problem);
    }
    field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
}

/// Where the project goes, with "Change…", and why the launcher refused it.
fn location_row(ui: &mut Ui, draft: &NewProjectDraft, parent: Option<&Path>) -> Option<Action> {
    let p = colors(ui);
    let mut action = None;
    frame::field_label(ui, "Location");
    ui.horizontal(|ui| {
        ui.set_min_height(Size::Regular.height());
        ui.spacing_mut().item_spacing.x = space::S8;
        icons::show(ui, Icon::Folder, 16.0, p.text_tertiary);
        match parent {
            Some(parent) => {
                let path = location(parent, &draft.name).display().to_string();
                let shown = truncate_middle(&path, 64);
                let label = ui.label(Text::Mono.color(shown, p.text_secondary));
                if path.chars().count() > 64 {
                    label.on_hover_text(path);
                }
            }
            None => {
                ui.label(Text::Callout.color(FINDING, p.text_tertiary));
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let change = Button::ghost("Change…")
                .size(Size::Small)
                .name("Change location");
            if change.show(ui).clicked() {
                action = Some(Action::Locate);
            }
        });
    });
    if let Some(refusal) = &draft.refusal {
        ui.add_space(space::S8);
        frame::problem(ui, refusal);
        if let Some(path) = &draft.open_instead {
            ui.add_space(space::S8);
            ui.horizontal(|ui| {
                ui.add_space(space::S20);
                if Button::secondary("Open it instead")
                    .size(Size::Small)
                    .show(ui)
                    .clicked()
                {
                    action = Some(Action::Open(path.clone()));
                }
            });
        }
    }
    action
}

#[cfg(test)]
mod tests;
