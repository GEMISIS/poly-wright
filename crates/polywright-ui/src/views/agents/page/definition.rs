//! The agent's whole definition as JSON, for power users: its file's
//! fields and its graph in a code editor, read back into the draft as it is
//! typed. Text that isn't a definition says what is wrong and keeps the
//! draft as it last was; saving waits until it reads. Either way, saving
//! checks it as any change is checked.

use eframe::egui::{self, Id, Ui, vec2};
use polywright_core::specialist::ProjectSpecialist;

use crate::model::agent_pages::raw;
use crate::theme::{Text, Tone, colors, space};
use crate::views::editor::{highlight, syntax::Language};
use crate::widgets::CodeEditor;

/// What the definition editor says of itself.
pub(crate) const ABOUT: &str = "The agent's whole definition, as JSON: what the fields show, \
    and everything else, such as its stages' context and how they connect. Saving checks it \
    the same way.";

/// What a definition that doesn't read says before why.
pub(crate) const NOT_YET: &str = "This isn't a definition PolyWright can read yet:";

/// How tall the editor is.
const HEIGHT: f32 = 520.0;

/// Draw `text`, the definition of `draft` being written. What reads
/// replaces the draft; returns why it doesn't, when it doesn't.
pub(crate) fn show(
    ui: &mut Ui,
    text: &mut String,
    draft: &mut ProjectSpecialist,
) -> Option<String> {
    let p = colors(ui);
    ui.add(egui::Label::new(Text::Callout.color(ABOUT, p.text_secondary)).wrap());
    ui.add_space(space::S8);
    let colors = crate::theme::syntax(ui);
    let marks = highlight::Marks::default();
    let dark = ui.visuals().dark_mode;
    let salt = highlight::salt(dark, Language::Json, &marks);
    let job = |text: &str| highlight::job(text, Language::Json, colors, &marks);
    let id = Id::unique(("polywright-agent-definition", &draft.id));
    let size = vec2(ui.available_width(), HEIGHT);
    let edited = ui
        .allocate_ui(size, |ui| {
            ui.set_min_size(size);
            CodeEditor::new(text, id, "The agent's definition")
                .layout(&job, salt)
                .show(ui)
        })
        .inner;
    let read = raw::parse_definition(text, &draft.id);
    if edited.response.changed()
        && let Ok(agent) = &read
    {
        *draft = agent.clone();
    }
    let problem = read.err()?;
    ui.add_space(space::S8);
    ui.label(Text::BodyStrong.color(NOT_YET, p.tone(Tone::Warning)));
    ui.add(egui::Label::new(Text::Callout.color(&problem, p.text)).wrap());
    Some(problem)
}
