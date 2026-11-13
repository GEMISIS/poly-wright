//! The exact fix for each problem a panel spec's check finds, for the
//! writer that has to make it.
//!
//! The check ([`panel_spec::validate`]) says what is wrong and where; a
//! writer that guesses the fix guesses again next round. The mistakes
//! writers make over and over (two components in one slot, a split's sides
//! named `first` and `children`, `direction: column`, a selection read
//! without its `$`) each get a suggestion here that is the edit itself,
//! written in the spec's own syntax ([`coach`]). A problem the check
//! already suggests fixes for keeps them.
//!
//! A writer gets [`ROUNDS`] rounds of fixes: every answer with problems
//! says how many are left ([`Rounds`]), counted per panel in the run's
//! staged folder, since each call is a process of its own.

use std::path::{Path, PathBuf};

use panel_spec::PanelSpec;
use panel_spec::error::{ErrorCode, PanelError};
use serde_json::Value;

/// The rounds of fixes a writer gets: what the panel designer's writer is
/// told it may take.
pub(crate) const ROUNDS: u32 = 3;

/// Where a run's rounds are counted, in its staged folder: a file per
/// panel.
pub(crate) const ROUNDS_DIR: &str = "rounds";

/// The split's sides as writers guess them, with the side each is.
const SIDES: [(&str, &str); 6] = [
    ("first", "a"),
    ("second", "b"),
    ("left", "a"),
    ("right", "b"),
    ("top", "a"),
    ("bottom", "b"),
];

/// How each layout form is written.
const FORMS: &str = "write it as exactly one of: `{split: {direction: horizontal, ratio: 0.5, \
    a: <slot or layout>, b: <slot or layout>}}`, `{tabs: [{title: <label>, content: <slot or \
    layout>}]}`, `{grid: {rows: 2, cols: 2, cells: [<slot>, ...]}}`, or a template `{template: \
    editor, main: <slot>, side: [<slot>, <slot>]}`";

/// How a binding is written.
const BINDINGS: &str = "a binding is one of: `bind: {item: kind/id}`, `bind: {item: $selection}`, \
    `bind: {items: [kind]}`, `bind: {linked: [$selection, link]}`; add `asset: <part>` to show \
    an item's file";

/// `errors`, the check's answer on the spec `spec` (when it parsed), each
/// once and each with the exact edit that fixes it as a suggestion.
pub(crate) fn coach(spec: Option<&PanelSpec>, errors: Vec<PanelError>) -> Vec<PanelError> {
    let mut seen: Vec<PanelError> = Vec::new();
    let mut out = Vec::new();
    for error in errors {
        if seen.contains(&error) {
            continue;
        }
        seen.push(error.clone());
        let fix = fix(spec, &error);
        out.push(error.suggest(fix));
    }
    out
}

/// The edit that fixes `error` in `spec`, when there is one to add.
fn fix(spec: Option<&PanelSpec>, error: &PanelError) -> Option<String> {
    let message = error.message.as_str();
    match error.code {
        ErrorCode::LayoutSlotMismatch if message.starts_with("two components fill slot") => {
            let slot = error.at.component.as_deref()?;
            spec.map(|spec| shared_slot(spec, slot))
        }
        ErrorCode::ParseError => parse_fix(message),
        ErrorCode::UnknownSelection if message.contains("with its $") => {
            let key = message.split(':').next().unwrap_or_default();
            let name = error.actual.as_deref()?;
            Some(format!(
                "write `{key}: ${name}`: a selection is read with its `$`"
            ))
        }
        ErrorCode::UnknownSelection if error.suggestions.is_empty() => {
            let name = error.actual.as_deref()?;
            Some(format!(
                "declare it: `selections: {{{name}: {{kind: <its kind>, default: first}}}}`, \
                 or read one that is declared"
            ))
        }
        _ => None,
    }
}

/// The fix for the slot `slot`, which more than one of `spec`'s
/// components fill: give each its own slot and place them all where it
/// was.
fn shared_slot(spec: &PanelSpec, slot: &str) -> String {
    let sharing: Vec<&str> = spec
        .components
        .iter()
        .filter(|instance| instance.slot.as_deref() == Some(slot))
        .map(|instance| instance.component.as_deref().unwrap_or("controls"))
        .collect();
    let mut names: Vec<String> = Vec::new();
    for component in &sharing {
        let base = component.trim_start_matches("view.").replace('.', "_");
        let mut name = base.clone();
        let mut n = 2;
        while names.contains(&name) || name == slot {
            name = format!("{base}_{n}");
            n += 1;
        }
        names.push(name);
    }
    let tabs: Vec<String> = names
        .iter()
        .map(|name| format!("{{title: <label>, content: {name}}}"))
        .collect();
    format!(
        "slot `{slot}` has {} components ({}), and a slot holds one: give each its own slot \
         (`slot: {}`) and put them where `{slot}` is in the layout, as a template slot's list \
         (`{slot}: [{}]`) or as tabs (`{{tabs: [{}]}}`)",
        sharing.len(),
        sharing.join(", "),
        names.join("`, `slot: "),
        names.join(", "),
        tabs.join(", ")
    )
}

/// The fix for the parse problem `message`, when it is one writers make.
fn parse_fix(message: &str) -> Option<String> {
    if message.contains("mapping values are not allowed") {
        return Some(quote_fix(message));
    }
    if message.contains("a layout map has one key") {
        return Some(format!("`layout:` holds one form: {FORMS}"));
    }
    if message.contains("split is {direction, ratio, a, b}") {
        return split_fix(message);
    }
    if message.contains("tabs is a list of {title, content}") {
        return Some(
            "each tab is `{title: <label>, content: <slot or layout>}`: the slot goes in \
             `content`"
                .to_owned(),
        );
    }
    if message.contains("expected one of `none`, `first`, `last_used`") {
        return Some(
            "a selection's `default` is `none`, `first` or `last_used`, never an item: write \
             `default: first`"
                .to_owned(),
        );
    }
    if message.contains("a binding needs one of") {
        return Some(BINDINGS.to_owned());
    }
    None
}

/// The fix for a string holding `: ` written unquoted, which YAML reads as
/// a second key: on the line `message` names, when it names one.
fn quote_fix(message: &str) -> String {
    let at =
        between(message, "at line ", " ").map_or(String::new(), |line| format!("on line {line}, "));
    format!(
        "{at}a value holding `: ` (a colon then a space) is read as another key unless it is \
         quoted: put the whole value in double quotes, as in `description: \"Levels: pick one \
         to edit\"`"
    )
}

/// The fix for a split written wrong, by what `message` says was wrong.
fn split_fix(message: &str) -> Option<String> {
    if let Some(field) = between(message, "unknown field `", "`") {
        return Some(match SIDES.iter().find(|(name, _)| *name == field) {
            Some((_, side)) => format!(
                "a split's sides are `a` and `b`: write `{side}:` for `{field}:`, as in \
                 `{{split: {{direction: horizontal, ratio: 0.5, a: <slot or layout>, b: <slot \
                 or layout>}}}}`"
            ),
            None => format!(
                "a split has `direction`, `ratio`, `a` and `b`, not `{field}`: for three \
                 or more, nest a split in `b`: `{{split: {{direction: vertical, a: x, b: \
                 {{split: {{direction: vertical, a: y, b: z}}}}}}}}`"
            ),
        });
    }
    if let Some(variant) = between(message, "unknown variant `", "`") {
        let direction = match variant {
            "row" | "columns" | "side_by_side" => "horizontal",
            _ => "vertical",
        };
        return Some(format!(
            "`direction` is `horizontal` (a left, b right) or `vertical` (a above, b \
             below), not `{variant}`: write `direction: {direction}`"
        ));
    }
    Some(format!(
        "each side of a split is a slot name or one layout: {FORMS}"
    ))
}

/// The text in `message` between the first `start` and the `end` after
/// it.
fn between<'a>(message: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let (_, rest) = message.split_once(start)?;
    rest.split_once(end).map(|(inside, _)| inside)
}

/// A run's rounds of fixes, counted per panel in its staged folder.
pub(crate) struct Rounds {
    /// The folder they are counted in.
    dir: PathBuf,
}

impl Rounds {
    /// The rounds of the run whose staged folder is `staged`.
    pub(crate) fn new(staged: &Path) -> Self {
        Self {
            dir: staged.join(ROUNDS_DIR),
        }
    }

    /// `answer`, a check's or a write's of the panel `id`, as it is when
    /// it found nothing (`clean`); else this round is counted and it says
    /// how many rounds are left (`rounds_left`) and what to do next.
    pub(crate) fn answer(&self, id: &str, mut answer: Value, clean: bool) -> Value {
        if clean {
            return answer;
        }
        let left = self.spend(id);
        let next = match left {
            0 => {
                "No rounds of fixes are left: make exactly the suggested edits and write the \
                 panel once more. If it still fails, submit {\"id\", \"title\", \"written\": false, \"why\"} \
                 (why: the errors left, in a sentence) and stop."
            }
            _ => "Make exactly the suggested edits, then write the panel again.",
        };
        answer["rounds_left"] = left.into();
        answer["next"] = next.into();
        answer
    }

    /// Count a round with problems for the panel `id`: how many are left
    /// after it. A count that can't be read starts again; one that can't
    /// be kept is only logged, never the writer's problem.
    fn spend(&self, id: &str) -> u32 {
        let path = self.dir.join(id);
        let used = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .unwrap_or(0)
            .saturating_add(1);
        let kept = std::fs::create_dir_all(&self.dir)
            .and_then(|()| std::fs::write(&path, used.to_string()));
        if let Err(error) = kept {
            tracing::warn!(%error, panel = id, "a writer's rounds could not be counted");
        }
        ROUNDS.saturating_sub(used)
    }
}

#[cfg(test)]
mod tests;
