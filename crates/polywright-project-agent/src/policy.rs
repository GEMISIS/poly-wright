//! The decision policy: when the Project Agent may act on its own and when it
//! must ask the user.
//!
//! Pure functions, no I/O. One-way doors are a floor nothing lowers:
//! [`DecisionCategory::always_one_way`] decides it for whole categories, and
//! the model's own judgment can only escalate a decision to one-way, never
//! bring one down to two-way. Above the floor, the user's preferences decide:
//! a project's preferences override the user's defaults, a category rule
//! overrides the autonomy level, and the autonomy level decides the rest.

use std::collections::BTreeMap;
use std::path::Path;

use polywright_core::command::CommandCategory;
use polywright_core::decision::{
    AutonomyLevel, CategoryRule, DecisionCategory, Door, Impact, Preferences,
};
use polywright_core::settings::UserSettings;

use crate::context_mcp::is_two_way_tool;
use crate::shell_command::{classify, shell_of};

/// The preferences in effect for one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectivePreferences {
    /// The autonomy level: the project's, or the user's default.
    pub autonomy: AutonomyLevel,
    /// Per-category rules, from the project.
    pub categories: BTreeMap<DecisionCategory, CategoryRule>,
}

/// Combine a project's preferences (from its manifest, if it has one) with the
/// user's settings. The project's autonomy level wins when it sets one; its
/// category rules always apply.
pub fn effective_preferences(
    project: Option<&Preferences>,
    user: &UserSettings,
) -> EffectivePreferences {
    let project = project.cloned().unwrap_or_default();
    EffectivePreferences {
        autonomy: project.autonomy.unwrap_or(user.autonomy),
        categories: project.categories,
    }
}

/// The door a decision really is: one-way whenever its category is, whatever
/// the model claimed; otherwise what the model claimed.
pub fn door(category: DecisionCategory, claimed: Door) -> Door {
    if category.always_one_way() {
        Door::OneWay
    } else {
        claimed
    }
}

/// What the policy says about a decision the Project Agent wants to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// Make it, show it, and record it in the ledger.
    Proceed,
    /// Ask the user instead.
    Ask(AskReason),
}

/// Why the user must be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AskReason {
    /// Decisions in this category are always one-way doors.
    OneWayCategory(DecisionCategory),
    /// The Project Agent judged the decision a one-way door.
    ClaimedOneWay,
    /// The preferences always ask about this category.
    CategoryRule(DecisionCategory),
    /// Guide me asks about every decision.
    GuideMe,
    /// Balanced asks about high-impact decisions.
    HighImpact,
    /// A panel's command in this category is a one-way door: it asks before
    /// every run, under every autonomy level.
    OneWayCommand(CommandCategory),
    /// Balanced and Guide me ask before every run of a panel's command the
    /// user has not always allowed.
    EveryRun,
}

impl AskReason {
    /// The reason in words, for the Project Agent.
    pub fn explain(self) -> String {
        match self {
            Self::OneWayCategory(category) => format!(
                "{} decisions are one-way doors, which always go to the user",
                category_name(category)
            ),
            Self::ClaimedOneWay => {
                "you judged this a one-way door, and those always go to the user".to_string()
            }
            Self::CategoryRule(category) => format!(
                "the user's preferences always ask about {} decisions",
                category_name(category)
            ),
            Self::GuideMe => {
                "the user chose Guide me, which asks before every decision".to_string()
            }
            Self::HighImpact => {
                "the user chose Balanced, which asks before high-impact decisions".to_string()
            }
            Self::OneWayCommand(category) => format!(
                "{} commands are one-way doors, which ask before every run",
                category.as_str()
            ),
            Self::EveryRun => "the user's autonomy level asks before each run of a panel's \
                               command they have not always allowed"
                .to_string(),
        }
    }
}

/// Whether the Project Agent may assume an answer to a decision in
/// `category` that it judged `claimed` with `impact`, under `preferences`.
///
/// In order: the one-way floor (the category, or the model's own claim) always
/// asks; then a category rule decides; then the autonomy level: Guide me asks,
/// Balanced asks only about high-impact decisions, and Autonomous proceeds.
pub fn assumption(
    preferences: &EffectivePreferences,
    category: DecisionCategory,
    claimed: Door,
    impact: Impact,
) -> Verdict {
    if category.always_one_way() {
        return Verdict::Ask(AskReason::OneWayCategory(category));
    }
    if claimed == Door::OneWay {
        return Verdict::Ask(AskReason::ClaimedOneWay);
    }
    match preferences.categories.get(&category) {
        Some(CategoryRule::AlwaysAsk) => return Verdict::Ask(AskReason::CategoryRule(category)),
        Some(CategoryRule::Proceed) => return Verdict::Proceed,
        None => {}
    }
    match (preferences.autonomy, impact) {
        (AutonomyLevel::GuideMe, _) => Verdict::Ask(AskReason::GuideMe),
        (AutonomyLevel::Balanced, Impact::High) => Verdict::Ask(AskReason::HighImpact),
        (AutonomyLevel::Balanced, Impact::Low) | (AutonomyLevel::Autonomous, _) => Verdict::Proceed,
    }
}

/// Whether a question the Project Agent wants to put to the user is shown,
/// under `preferences`. A question that recommends no option is always
/// shown: there is nothing to go on with in its place. One that does is a
/// decision the agent is ready to make, so it is shown exactly when the agent
/// may not assume it ([`assumption`]): a one-way door at every level, every
/// question under Guide me, a high-impact one under Balanced, and whatever a
/// category rule says.
pub fn pose_question(
    preferences: &EffectivePreferences,
    category: DecisionCategory,
    claimed: Door,
    impact: Impact,
    recommends: bool,
) -> bool {
    !recommends || assumption(preferences, category, claimed, impact) != Verdict::Proceed
}

/// Whether a panel's command in `category` may run without asking, under
/// `preferences`, when the user has (`remembered`) or hasn't always allowed
/// it in that panel.
///
/// One-way categories (external, spending, destructive) ask before every
/// run, whatever the level and whatever was remembered: they can never be
/// always allowed. Autonomous runs the rest silently; Balanced and Guide me
/// ask before every run unless the user always allowed it.
pub fn panel_command(
    preferences: &EffectivePreferences,
    category: CommandCategory,
    remembered: bool,
) -> Verdict {
    if category.is_one_way() {
        return Verdict::Ask(AskReason::OneWayCommand(category));
    }
    match (preferences.autonomy, remembered) {
        (AutonomyLevel::Autonomous, _) | (_, true) => Verdict::Proceed,
        (AutonomyLevel::Balanced | AutonomyLevel::GuideMe, false) => {
            Verdict::Ask(AskReason::EveryRun)
        }
    }
}

/// Whether to ask the user before dispatching a specialist: Guide me asks
/// first; Balanced and Autonomous proceed (the work lands in its own copy,
/// with undo). A run that `spends` (an agent that makes media on a paid
/// model) is a spending decision: Balanced asks first too, Autonomous runs
/// it and shows its cost, and a spending rule decides over both.
pub fn ask_before_dispatch(preferences: &EffectivePreferences, spends: bool) -> bool {
    if spends {
        match preferences.categories.get(&DecisionCategory::Spending) {
            Some(CategoryRule::AlwaysAsk) => return true,
            Some(CategoryRule::Proceed) => return false,
            None => {}
        }
    }
    match preferences.autonomy {
        AutonomyLevel::GuideMe => true,
        AutonomyLevel::Balanced => spends,
        AutonomyLevel::Autonomous => false,
    }
}

/// Whether a project specialist the agent creator designed is saved without
/// asking. Saving one is a two-way door: it can be removed again, and it
/// works in a private copy of the project whose changes land with undo, so
/// it is decided as a `code` assumption under the preferences. One that
/// only reads is low impact; one that can change files or run commands
/// (each command still asks) is high impact. So Autonomous saves both,
/// Balanced saves one that only reads, and Guide me asks about both.
/// Creating one spends nothing: its runs that do ask as spending
/// ([`ask_before_dispatch`]).
pub fn accept_specialist(preferences: &EffectivePreferences, changes_things: bool) -> bool {
    let impact = match changes_things {
        true => Impact::High,
        false => Impact::Low,
    };
    assumption(preferences, DecisionCategory::Code, Door::TwoWay, impact) == Verdict::Proceed
}

/// Leviath's tools that only read the project.
const FILE_READERS: [&str; 4] = ["read_file", "read_files", "list_dir", "search_files"];

/// What a request's prompt says of a file reader's call that reaches past
/// the task's workspace.
pub const READS_OUTSIDE: &str = "It reads outside the task's workspace.";

/// The category of the shell command a request's `tool` (a call in one
/// line, such as `shell: npm test`) runs in the task's `workdir`; `None`
/// for any other tool.
pub fn shell_category(tool: Option<&str>, workdir: &Path) -> Option<CommandCategory> {
    tool.and_then(shell_of)
        .map(|command| classify(command, workdir))
}

/// The door of a request a specialist still asks the user about, by what
/// its `tool` would do: a shell command by its category (`shell`, from
/// [`shell_category`]: one-way only when it reaches outside, spends or
/// destroys); a file reader by its paths, two-way inside the task's
/// `workdir` and one-way past it ([`reads_outside`]); the store's readers
/// and its look, which only draws and judges a preview, two-way
/// ([`is_two_way_tool`]); and anything else, a question with no tool
/// included, one-way, so the user decides.
pub fn interaction_door(
    tool: Option<&str>,
    shell: Option<CommandCategory>,
    workdir: &Path,
) -> Door {
    let Some(tool) = tool else {
        return Door::OneWay;
    };
    let name = tool_named(tool);
    let two_way = match shell {
        Some(category) => !category.is_one_way(),
        None if FILE_READERS.contains(&name) => !reads_outside(tool, workdir),
        None => is_two_way_tool(name),
    };
    match two_way {
        true => Door::TwoWay,
        false => Door::OneWay,
    }
}

/// Whether `tool`, a file reader's call in one line (`read_file: a.txt`),
/// reads past the task's `workdir`: an absolute path elsewhere, a `..`
/// that escapes, a home path; or paths it can't tell.
pub fn reads_outside(tool: &str, workdir: &Path) -> bool {
    if !FILE_READERS.contains(&tool_named(tool)) {
        return false;
    }
    let detail = tool.split_once(':').map_or("", |(_, detail)| detail).trim();
    match read_paths(detail) {
        Some(paths) => paths
            .iter()
            .any(|path| !crate::shell_command::inside(workdir, path, workdir)),
        None => true,
    }
}

/// The tool a call in one line names.
fn tool_named(tool: &str) -> &str {
    tool.split_once(':').map_or(tool, |(name, _)| name).trim()
}

/// The paths a file reader's call `detail` names: none for no detail (the
/// workspace itself), those under `path` and `paths` of its arguments, or
/// the detail itself as one path; `None` when its arguments can't be read
/// (cut short, say).
fn read_paths(detail: &str) -> Option<Vec<String>> {
    if !detail.starts_with('{') {
        return Some(
            Some(detail)
                .filter(|d| !d.is_empty())
                .map(str::to_string)
                .into_iter()
                .collect(),
        );
    }
    let arguments: serde_json::Value = serde_json::from_str(detail).ok()?;
    let one = arguments["path"].as_str().into_iter();
    let many = arguments["paths"].as_array().into_iter().flatten();
    Some(
        one.chain(many.filter_map(serde_json::Value::as_str))
            .map(str::to_string)
            .collect(),
    )
}

/// A category's name in words, such as `dependencies`.
pub fn category_name(category: DecisionCategory) -> &'static str {
    match category {
        DecisionCategory::Product => "product",
        DecisionCategory::Design => "design",
        DecisionCategory::Code => "code",
        DecisionCategory::Testing => "testing",
        DecisionCategory::Dependencies => "dependencies",
        DecisionCategory::Architecture => "architecture",
        DecisionCategory::Data => "data",
        DecisionCategory::Destructive => "destructive",
        DecisionCategory::External => "external",
        DecisionCategory::Spending => "spending",
        DecisionCategory::Security => "security",
        DecisionCategory::Licensing => "licensing",
        DecisionCategory::Environment => "environment",
        DecisionCategory::Other => "other",
    }
}

/// The preferences in words, for a specialist's `autonomy` input: which of
/// the choices its work raises it asks the user about, and which it decides
/// itself, recording the assumption. One-way doors always go to the user.
pub fn for_specialists(preferences: &EffectivePreferences) -> String {
    let autonomy = match preferences.autonomy {
        AutonomyLevel::GuideMe => {
            "Autonomy: Guide me. Ask the user before every choice the inputs and the files \
             don't settle, explaining the options."
        }
        AutonomyLevel::Balanced => {
            "Autonomy: Balanced. Ask the user about high-impact two-way doors; on low-impact \
             ones, decide, and record the assumption in your output."
        }
        AutonomyLevel::Autonomous => {
            "Autonomy: Autonomous. Decide every two-way door yourself, record each assumption \
             in your output, and keep it easy to revert. Shell commands that only change \
             this task's workspace (builds, tests, scripts) run without asking. These still \
             ask the user: publishing, deploying or pushing (git push, npm or cargo publish, \
             gh, scp, rsync or curl to another host); installing software outside the \
             project (brew, apt, pip, npm -g, cargo install); anything that spends money; \
             sudo; deleting or changing anything outside the workspace."
        }
    };
    with_rules(autonomy, preferences)
}

/// `autonomy`, the one-way floor, and the category rules, in words.
fn with_rules(autonomy: &str, preferences: &EffectivePreferences) -> String {
    let mut text = format!(
        "{autonomy}\nOne-way doors always go to the user: architecture, data, destructive, \
         external, spending, security, licensing and environment decisions, and anything else \
         that would be hard to undo."
    );
    let rules: Vec<String> = preferences
        .categories
        .iter()
        .map(|(category, rule)| {
            let name = category_name(*category);
            match rule {
                CategoryRule::AlwaysAsk => format!("always ask about {name}"),
                CategoryRule::Proceed => format!("proceed without asking on {name}"),
            }
        })
        .collect();
    if !rules.is_empty() {
        text.push_str(&format!(
            "\nCategory rules (they override the autonomy level on two-way doors): {}.",
            rules.join("; ")
        ));
    }
    text
}

/// The preferences in words, for the Project Agent's instructions.
pub fn describe(preferences: &EffectivePreferences) -> String {
    let autonomy = match preferences.autonomy {
        AutonomyLevel::GuideMe => {
            "Autonomy: Guide me. Ask the user before every decision, explaining the options, \
             and before dispatching a specialist."
        }
        AutonomyLevel::Balanced => {
            "Autonomy: Balanced. Ask the user about high-impact two-way doors; on low-impact \
             ones, decide and record the assumption with record_assumption."
        }
        AutonomyLevel::Autonomous => {
            "Autonomy: Autonomous. Decide every two-way door yourself and record each \
             assumption with record_assumption."
        }
    };
    with_rules(autonomy, preferences)
}

#[cfg(test)]
mod tests;
