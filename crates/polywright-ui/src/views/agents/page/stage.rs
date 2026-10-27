//! The stage the user picked in an agent's flow: what it does, the models
//! it runs on, what it may do, how long it may take, its instructions, and
//! where the run goes from it.

use eframe::egui::{self, Margin, Ui};

use crate::theme::{Text, Tone, colors, radius, space};
use crate::views::agents::fact;
use crate::views::agents::flow::{Stage, Step, title};
use crate::widgets::{CardOpts, card, tag};

/// The models a stage runs on, in words: `sora-2, then sora-2-pro if it
/// can't`; the user's default model when it names none.
pub(crate) fn models_words(models: &[String]) -> String {
    match models {
        [] => "Your default model".to_string(),
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first}, then {} if it can’t", rest.join(", then ")),
    }
}

/// How long a stage may take, in words: `Up to 30 turns · comes back at
/// most 2 times`; `None` when it caps neither.
pub(crate) fn limits_words(stage: &Stage) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(turns) = stage.turns {
        parts.push(match turns {
            1 => "Up to 1 turn".to_string(),
            many => format!("Up to {many} turns"),
        });
    }
    if let Some(revisits) = stage.revisits {
        parts.push(match revisits {
            1 => "comes back at most once".to_string(),
            many => format!("comes back at most {many} times"),
        });
    }
    let text = parts.join(" · ");
    (!text.is_empty()).then(|| crate::views::agents::words::sentence(&text))
}

/// Where the run goes from `stage`, each in a line: `Generate, once the
/// brief is written`.
pub(crate) fn next_words(stage: &Stage, steps: &[Step]) -> Vec<String> {
    steps
        .iter()
        .filter(|step| step.from == stage.name)
        .map(|step| format!("{}, {}", title(&step.to), step.words))
        .collect()
}

/// Draw `stage`, with `steps` saying where the run goes from it.
pub(crate) fn show(ui: &mut Ui, stage: &Stage, steps: &[Step]) {
    let p = colors(ui);
    card(ui, CardOpts::default(), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(Text::Headline.color(&stage.title, p.text));
            if stage.entry {
                tag(ui, "starts here", Tone::Accent);
            }
            if stage.output {
                tag(ui, "hands back the result", Tone::Success);
            }
        });
        if !stage.description.is_empty() {
            ui.add_space(space::S2);
            let about = Text::Callout.color(&stage.description, p.text_secondary);
            ui.add(egui::Label::new(about).wrap());
        }
        ui.add_space(space::S12);
        ui.spacing_mut().item_spacing.y = space::S4;
        fact(ui, "Model", &models_words(&stage.models));
        if let Some(effort) = &stage.effort {
            fact(ui, "Effort", &crate::views::agents::words::sentence(effort));
        }
        fact(ui, "Can", &stage.abilities);
        if let Some(limits) = limits_words(stage) {
            fact(ui, "Turns", &limits);
        }
        let next = next_words(stage, steps);
        if !next.is_empty() {
            fact(ui, "Then", &next.join("\n"));
        }
        if !stage.instructions.is_empty() {
            ui.add_space(space::S12);
            ui.label(Text::Label.color("INSTRUCTIONS", p.text_tertiary));
            ui.add_space(space::S4);
            instructions(ui, &stage.instructions);
        }
    });
}

/// A stage's instructions, as its model reads them, on a quiet well.
fn instructions(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.base)
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
        });
}

#[cfg(test)]
mod tests;
