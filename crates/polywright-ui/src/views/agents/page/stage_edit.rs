//! The stage the user picked, while they change the agent: its
//! instructions in a text editor, its models in order with the ones that
//! fit to add, how hard its model thinks, its tools as switches, and how
//! many turns it may take.

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::agent_page::StageChoices;
use serde_json::Value;

use crate::icons::Icon;
use crate::model::agent_pages::edit;
use crate::theme::{Text, Tone, colors, space};
use crate::views::agents::flow::Stage;
use crate::widgets::{
    Button, CardOpts, IconButton, Size, TextArea, card, compact_field, pick_menu, segmented, tag,
    toggle,
};

/// The efforts a stage's model may think at, as the graph names them.
pub(crate) const EFFORTS: [&str; 3] = ["low", "medium", "high"];

/// The tools a working stage may be given: Leviath's built-in ones, as the
/// agent creator gives them.
pub(crate) const TOOLS: [&str; 11] = [
    "read_file",
    "read_files",
    "list_dir",
    "write_file",
    "edit_file",
    "shell",
    "which_command",
    "system_info",
    "context_write",
    "context_append",
    "context_read",
];

/// What a tool lets a stage do, in words for its switch.
pub(crate) fn tool_words(tool: &str) -> String {
    let words = match tool {
        "read_file" => "Read a file",
        "read_files" => "Read several files at once",
        "list_dir" => "List what's in a folder",
        "write_file" => "Write files (asks you first)",
        "edit_file" => "Edit files (asks you first)",
        "shell" | "bash" => "Run commands (asks you each time)",
        "which_command" => "Check which commands are installed",
        "system_info" => "Read details of your system",
        "context_write" => "Write notes for later stages",
        "context_append" => "Add to its notes",
        "context_read" => "Read its notes",
        "ask_user_choice" => "Ask you to choose",
        "ask_user_text" => "Ask you a question",
        "ask_user_confirm" => "Ask you to confirm",
        other => return format!("Use {other}"),
    };
    words.to_string()
}

/// The tools `stage` may be given, each with whether it has it: the
/// built-in ones and any it names besides. None for a stage that hands
/// the run's result back, or whose model makes media and takes no tools.
pub(crate) fn offered(stage: &Stage, makes_media: bool) -> Vec<(String, bool)> {
    if stage.output || makes_media {
        return Vec::new();
    }
    let mut tools: Vec<String> = TOOLS.iter().map(|tool| tool.to_string()).collect();
    tools.extend(
        stage
            .tools
            .iter()
            .filter(|tool| !TOOLS.contains(&tool.as_str()))
            .cloned(),
    );
    tools
        .into_iter()
        .map(|tool| {
            let on = stage.tools.contains(&tool);
            (tool, on)
        })
        .collect()
}

/// What a model offered for a stage says beside its name: why it fits.
fn reasons(choices: Option<&StageChoices>, name: &str) -> Option<String> {
    let candidate = choices?.models.iter().find(|model| model.name == name)?;
    Some(candidate.reasons.join(" · "))
}

/// Draw `stage` for changing, in `graph`, the agent's draft.
pub(crate) fn show(ui: &mut Ui, stage: &Stage, choices: Option<&StageChoices>, graph: &mut Value) {
    let p = colors(ui);
    card(ui, CardOpts::default(), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(Text::Headline.color(&stage.title, p.text));
            tag(ui, "editing", Tone::Accent);
        });
        if !stage.description.is_empty() {
            ui.add_space(space::S2);
            let about = Text::Callout.color(&stage.description, p.text_secondary);
            ui.add(egui::Label::new(about).wrap());
        }
        ui.add_space(space::S16);
        heading(ui, "INSTRUCTIONS");
        let mut text = stage.instructions.clone();
        let name = format!("Instructions for the {} stage", stage.title);
        let field = TextArea::new(&mut text, &name).rows(6, 20).show(ui);
        if field.response.changed() {
            edit::set_instructions(graph, &stage.name, &text);
        }
        ui.add_space(space::S16);
        heading(ui, "MODELS");
        models(ui, stage, choices, graph);
        ui.add_space(space::S16);
        heading(ui, "EFFORT");
        effort(ui, stage, graph);
        ui.add_space(space::S16);
        heading(ui, "TOOLS");
        let makes_media = choices.is_some_and(|choices| {
            choices
                .needs
                .iter()
                .any(|need| need.direction == polywright_core::capability::Direction::Write)
        });
        tools(ui, stage, makes_media, graph);
        ui.add_space(space::S16);
        heading(ui, "TURNS");
        turns(ui, stage, graph);
    });
}

/// A quiet heading over one of the stage's settings.
fn heading(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.label(Text::Label.color(text, p.text_tertiary));
    ui.add_space(space::S4);
}

/// The stage's models in the order they are tried, each with why it fits
/// and controls to move or remove it, then the fitting ones to add.
fn models(ui: &mut Ui, stage: &Stage, choices: Option<&StageChoices>, graph: &mut Value) {
    let p = colors(ui);
    let mut listed = stage.models.clone();
    let mut changed = false;
    if listed.is_empty() {
        let none = "None named: it runs on your default model.";
        ui.label(Text::Callout.color(none, p.text_secondary));
    }
    let count = listed.len();
    for at in 0..count {
        let name = listed[at].clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            let order = Text::MonoSmall.color(format!("{}", at + 1), p.text_tertiary);
            ui.label(order);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(Text::BodyStrong.color(&name, p.text));
                let (why, tone) = match reasons(choices, &name) {
                    Some(why) => (why, p.text_tertiary),
                    None => (
                        "Not among the models that fit this stage".to_string(),
                        p.warning,
                    ),
                };
                ui.label(Text::Caption.color(why, tone));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let remove = IconButton::new(Icon::Close, format!("Remove {name}"));
                if remove.show(ui).clicked() {
                    listed.remove(at);
                    changed = true;
                }
                let down = IconButton::new(Icon::ArrowDown, format!("Try {name} later"))
                    .enabled(at + 1 < count);
                if down.show(ui).clicked() {
                    listed.swap(at, at + 1);
                    changed = true;
                }
                let up =
                    IconButton::new(Icon::ArrowUp, format!("Try {name} sooner")).enabled(at > 0);
                if up.show(ui).clicked() {
                    listed.swap(at, at - 1);
                    changed = true;
                }
            });
        });
        if changed {
            break;
        }
    }
    ui.add_space(space::S4);
    match choices {
        Some(choices) => {
            let addable: Vec<&str> = choices
                .models
                .iter()
                .map(|model| model.name.as_str())
                .filter(|name| !listed.iter().any(|have| have == name))
                .collect();
            if addable.is_empty() {
                let all = "Every model that fits is listed.";
                ui.label(Text::Caption.color(all, p.text_tertiary));
            } else {
                let options: Vec<String> = addable
                    .iter()
                    .map(|name| match reasons(Some(choices), name) {
                        Some(why) if !why.is_empty() => format!("{name} — {why}"),
                        _ => name.to_string(),
                    })
                    .collect();
                let add = Button::secondary("Add a model")
                    .icon(Icon::Plus)
                    .trailing_icon(Icon::ChevronDown)
                    .size(Size::Small)
                    .name(format!("Add a model to the {} stage", stage.title));
                if let Some(at) = pick_menu(ui, add, &options) {
                    listed.push(addable[at].to_string());
                    changed = true;
                }
            }
        }
        None => {
            let unread = "PolyWright couldn't read which models fit, so none can be added now.";
            ui.label(Text::Caption.color(unread, p.text_tertiary));
        }
    }
    if changed {
        edit::set_models(graph, &stage.name, &listed);
    }
}

/// How hard the stage's model thinks: low, medium or high.
fn effort(ui: &mut Ui, stage: &Stage, graph: &mut Value) {
    let current = stage.effort.as_deref().unwrap_or("medium");
    let mut at = EFFORTS
        .iter()
        .position(|effort| *effort == current)
        .unwrap_or(1);
    let name = format!("Effort of the {} stage", stage.title);
    if segmented(ui, &mut at, &["Low", "Medium", "High"], &name).changed() {
        edit::set_effort(graph, &stage.name, EFFORTS[at]);
    }
}

/// The stage's tools as switches, or why it has none to choose.
fn tools(ui: &mut Ui, stage: &Stage, makes_media: bool, graph: &mut Value) {
    let p = colors(ui);
    let offered = offered(stage, makes_media);
    if offered.is_empty() {
        let why = match stage.output {
            true => "It hands back the run's result, so it has no other tools.",
            false => "Its model makes media, so it takes no tools.",
        };
        ui.label(Text::Callout.color(why, p.text_secondary));
        return;
    }
    ui.spacing_mut().item_spacing.y = space::S4;
    for (tool, mut on) in offered {
        if toggle(ui, &mut on, &tool_words(&tool)).changed() {
            edit::set_tool(graph, &stage.name, &tool, on);
        }
    }
}

/// The most turns the stage may take, as a number; empty for no cap.
fn turns(ui: &mut Ui, stage: &Stage, graph: &mut Value) {
    let p = colors(ui);
    let mut text = stage
        .turns
        .map(|turns| turns.to_string())
        .unwrap_or_default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.set_max_width(320.0);
        let name = format!("Most turns for the {} stage", stage.title);
        let field = compact_field(ui, &mut text, (&name, "No limit"), Size::Small.height());
        if field.changed() {
            let typed = text.trim();
            if typed.is_empty() {
                edit::set_turns(graph, &stage.name, None);
            } else if let Ok(turns) = typed.parse::<u64>() {
                edit::set_turns(graph, &stage.name, Some(turns.max(1)));
            }
        }
        ui.label(Text::Caption.color("turns at most", p.text_tertiary));
    });
}

#[cfg(test)]
mod tests;
