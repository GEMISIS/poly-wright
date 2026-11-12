//! What the "New specialist" card says, as plain text: the window's card
//! draws these words, and `polywright chat` prints them, so a proposal
//! reads the same wherever it is answered.

use polywright_core::specialist::{ProjectSpecialist, stage_models};

use super::super::words;

/// What the card's label says.
pub const LABEL: &str = "New specialist";

/// What the card says while an accepted specialist is being saved.
pub const SAVING: &str = "Saving it with the project…";

/// What heads the issues Leviath's validation found.
pub const ISSUES_HEADING: &str = "Leviath’s check of its graph found:";

/// The card's tag: whether the specialist changes files.
pub fn tag(read_only: bool) -> &'static str {
    match read_only {
        true => "read-only",
        false => "changes files",
    }
}

/// The card's facts about `specialist`, by label, in the order the card
/// shows them: what it can do, the content it works with, what it consumes
/// and produces, and the models its stages run on (one line a stage). Why
/// it runs on those models is [`ProjectSpecialist::model_reason`], shown
/// under them.
pub fn facts(specialist: &ProjectSpecialist) -> Vec<(&'static str, String)> {
    let mut facts = vec![("Can", words::abilities(&specialist.graph))];
    if !specialist.needs.is_empty() {
        let needs: Vec<String> = specialist.needs.iter().map(words::need_phrase).collect();
        facts.push(("Works with", needs.join(" · ")));
    }
    if !specialist.consumes.is_empty() || !specialist.produces.is_empty() {
        facts.push(("Consumes", words::kinds_phrase(&specialist.consumes)));
        facts.push(("Produces", words::kinds_phrase(&specialist.produces)));
    }
    facts.push(models(specialist));
    facts
}

/// The models each stage runs on; a design that names none per stage
/// shows its route, or the user's default.
fn models(specialist: &ProjectSpecialist) -> (&'static str, String) {
    let named = stage_models(&specialist.graph)
        .iter()
        .any(|stage| !stage.models.is_empty());
    if named {
        return ("Models", words::stage_lines(&specialist.graph).join("\n"));
    }
    let model = specialist
        .route
        .as_ref()
        .map_or_else(|| "Your default model".to_string(), words::route_text);
    ("Model", model)
}

/// The warning that validation found `count` issues, read in the card's
/// Details.
pub fn issues_warning(count: usize) -> String {
    match count {
        1 => "Validation found 1 issue. Read it in Details before you accept.".to_string(),
        many => format!("Validation found {many} issues. Read them in Details before you accept."),
    }
}

/// What an accepted specialist's card says once it is saved.
pub fn added(name: &str) -> String {
    format!("Added {name} to this project’s agents.")
}

/// What a declined specialist's card says.
pub fn declined(name: &str) -> String {
    format!("Declined the {name} specialist.")
}
