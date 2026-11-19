//! What PolyWright offers for a project before any model has read it: what
//! a look through its folder found, and the panels worth adding.
//!
//! A project opens on its workspace at once, and the Project Agent's chat
//! says what [`found`] shows: the kind of work the folder is, a few facts
//! about it, and a [`Suggestion`] for each panel worth having. All of it
//! comes from the project's map ([`ProjectMap`]), which the scan makes
//! without a model, so it is there as the window opens. Reading the
//! project with a model ([`Command::LookDeeper`](crate::Command)) only
//! ever starts when the user asks for it; what it learns is merged into
//! the map, and the suggestions made again from it.

use serde::{Deserialize, Serialize};

use crate::project_map::{ProjectMap, domains};

/// The most suggestions shown at once.
pub const MAX_SUGGESTIONS: usize = 5;

/// The most kinds of things a read project gets a suggestion for.
pub const MAX_KIND_SUGGESTIONS: usize = 2;

/// The most tools the facts name.
pub const MAX_TOOLS: usize = 4;

/// What the headline says when nothing shows what the project is.
pub const LOOKED: &str = "PolyWright looked through this folder.";

/// One thing worth adding to the project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    /// Its id, the same each time the project is looked through.
    pub id: String,
    /// What it is called.
    pub title: String,
    /// What it shows, in a sentence.
    pub why: String,
    /// What the panel's proposal is asked for when the user adds it.
    pub request: String,
}

/// How far reading the project with a model has come.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reading {
    /// Nobody asked for it: the scan alone speaks.
    #[default]
    NotAsked,
    /// The explorer is reading the project.
    Reading,
    /// The explorer read it.
    Read,
}

/// What a look through the project found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// What the project looks like, in a sentence.
    pub headline: String,
    /// A few facts about it: its size, its tools, the things it keeps.
    pub facts: Vec<String>,
    /// What is worth adding.
    pub suggestions: Vec<Suggestion>,
    /// How far reading it with a model has come.
    pub reading: Reading,
}

impl Found {
    /// Whether there is nothing to say: the folder is empty.
    pub fn is_empty(&self) -> bool {
        self.headline.is_empty()
    }
}

impl Suggestion {
    /// A panel the Project Agent suggested, `title`, and `why` it would
    /// help: its id is `agent/<slug of the title>`.
    pub fn from_agent(title: &str, why: &str) -> Self {
        suggestion(AGENT_SOURCE, title.trim(), why.trim())
    }
}

/// Where the Project Agent's own suggestions come from, in their ids.
pub const AGENT_SOURCE: &str = "agent";

/// [`found`], led by the panels the Project Agent `suggested` this
/// session: its suggestions first, then the scan's that are not called the
/// same, [`MAX_SUGGESTIONS`] at most. An empty folder still carries the
/// agent's suggestions, under no headline.
pub fn found_with(map: &ProjectMap, reading: Reading, suggested: &[Suggestion]) -> Found {
    let mut found = found(map, reading);
    let scanned = std::mem::take(&mut found.suggestions);
    for suggestion in suggested.iter().cloned().chain(scanned) {
        let known = found
            .suggestions
            .iter()
            .any(|kept| kept.title.eq_ignore_ascii_case(&suggestion.title));
        if !known {
            found.suggestions.push(suggestion);
        }
    }
    found.suggestions.truncate(MAX_SUGGESTIONS);
    found
}

/// What `map` shows of its project, with reading it at `reading`. An empty
/// folder shows nothing.
pub fn found(map: &ProjectMap, reading: Reading) -> Found {
    if map.is_empty() {
        return Found::default();
    }
    let profiles: Vec<&domains::DomainProfile> = map
        .domains
        .iter()
        .filter_map(|finding| domains::profile(&finding.domain))
        .collect();
    let headline = match (map.summary.trim(), profiles.first()) {
        (summary, _) if !summary.is_empty() => summary.to_string(),
        (_, Some(profile)) => format!("This looks like a {} project.", profile.name),
        (_, None) => LOOKED.to_string(),
    };
    let mut suggestions: Vec<Suggestion> = profiles
        .iter()
        .flat_map(|profile| {
            profile
                .starters
                .iter()
                .map(|(title, shows)| suggestion(profile.id, title, shows))
        })
        .collect();
    // The kinds of things a project keeps are worth a panel once they were
    // read, or when nothing else says what the project is.
    if map.explored || suggestions.is_empty() {
        let kinds = map.kinds.iter().take(MAX_KIND_SUGGESTIONS).map(|kind| {
            let shows = format!("The project's {} in {}.", kind.name, kind.folder);
            suggestion("kind", &kind.name, &shows)
        });
        suggestions.splice(0..0, kinds);
    }
    suggestions.truncate(MAX_SUGGESTIONS);
    Found {
        headline,
        facts: facts(map),
        suggestions,
        reading,
    }
}

/// The suggestion for a panel `title` that `shows` something, from `source`.
fn suggestion(source: &str, title: &str, shows: &str) -> Suggestion {
    let slug: String = title
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_lowercase(),
            false => '-',
        })
        .collect();
    Suggestion {
        id: format!("{source}/{slug}"),
        title: title.to_string(),
        why: shows.to_string(),
        request: format!("Add a panel for this project: {title}. {shows}"),
    }
}

/// A few facts about `map`'s project: its size, its tools, and the things
/// it keeps.
fn facts(map: &ProjectMap) -> Vec<String> {
    let totals = map.totals;
    let mut facts = vec![format!(
        "{} in {}",
        count(totals.files, "file"),
        count(totals.folders, "folder")
    )];
    let tools: Vec<&str> = map
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .take(MAX_TOOLS)
        .collect();
    if !tools.is_empty() {
        facts.push(format!("Uses {}", tools.join(", ")));
    }
    facts.extend(
        map.kinds
            .iter()
            .map(|kind| format!("{} {}", kind.count, kind.name)),
    );
    facts
}

/// `count` of `noun`, such as "1 file" or "12 files".
fn count(count: usize, noun: &str) -> String {
    match count {
        1 => format!("1 {noun}"),
        count => format!("{count} {noun}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_map::{CandidateKind, DomainFinding, ExistingTool, Totals};

    fn game() -> ProjectMap {
        ProjectMap {
            domains: vec![DomainFinding {
                domain: "game".to_string(),
                evidence: vec!["project.godot".to_string()],
            }],
            tools: vec![ExistingTool {
                name: "git".to_string(),
                kind: "version control".to_string(),
                evidence: ".git".to_string(),
            }],
            kinds: vec![CandidateKind {
                name: "Levels".to_string(),
                folder: "levels".to_string(),
                count: 3,
                ..CandidateKind::default()
            }],
            totals: Totals {
                files: 42,
                folders: 1,
                truncated: false,
            },
            ..ProjectMap::default()
        }
    }

    #[test]
    fn an_empty_folder_shows_nothing() {
        let found = found(&ProjectMap::default(), Reading::NotAsked);
        assert!(found.is_empty());
        assert!(found.suggestions.is_empty());
    }

    #[test]
    fn a_scanned_project_says_what_it_is_and_suggests_its_domain_s_panels() {
        let found = found(&game(), Reading::NotAsked);
        assert!(!found.is_empty());
        assert_eq!(found.headline, "This looks like a game project.");
        assert_eq!(
            found.facts,
            ["42 files in 1 folder", "Uses git", "3 Levels"]
        );
        let titles: Vec<&str> = found.suggestions.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Level editor",
                "Sprite and asset board",
                "Run and build buttons"
            ]
        );
        let first = &found.suggestions[0];
        assert_eq!(first.id, "game/level-editor");
        assert!(
            first
                .request
                .starts_with("Add a panel for this project: Level editor.")
        );
        assert_eq!(found.reading, Reading::NotAsked);
    }

    #[test]
    fn a_read_project_leads_with_its_summary_and_its_kinds() {
        let map = ProjectMap {
            summary: " A platformer about a lighthouse keeper. ".to_string(),
            explored: true,
            ..game()
        };
        let found = found(&map, Reading::Read);
        assert_eq!(found.headline, "A platformer about a lighthouse keeper.");
        assert_eq!(found.suggestions[0].title, "Levels");
        assert_eq!(found.suggestions[0].why, "The project's Levels in levels.");
        assert_eq!(found.suggestions.len(), 4);
        assert_eq!(found.reading, Reading::Read);
    }

    #[test]
    fn a_project_nothing_names_is_still_looked_through() {
        let map = ProjectMap {
            domains: vec![DomainFinding {
                domain: "unheard of".to_string(),
                evidence: Vec::new(),
            }],
            tools: Vec::new(),
            totals: Totals {
                files: 1,
                folders: 2,
                truncated: false,
            },
            ..game()
        };
        let found = found(&map, Reading::Reading);
        assert_eq!(found.headline, LOOKED);
        assert_eq!(found.facts, ["1 file in 2 folders", "3 Levels"]);
        assert_eq!(found.suggestions.len(), 1);
        assert_eq!(found.suggestions[0].id, "kind/levels");
    }

    #[test]
    fn the_agent_s_suggestions_lead_the_scan_s_and_are_said_once() {
        let board = Suggestion::from_agent(" Task board ", " What is left to do. ");
        assert_eq!(board.id, "agent/task-board");
        assert_eq!(board.title, "Task board");
        assert_eq!(
            board.request,
            "Add a panel for this project: Task board. What is left to do."
        );
        // The scan's suggestion of the same name gives way to the agent's.
        let editor = Suggestion::from_agent("level editor", "Lay the levels out.");
        let found = found_with(&game(), Reading::NotAsked, &[board.clone(), editor]);
        let ids: Vec<&str> = found.suggestions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "agent/task-board",
                "agent/level-editor",
                "game/sprite-and-asset-board",
                "game/run-and-build-buttons"
            ]
        );
        assert_eq!(found.headline, "This looks like a game project.");
        // An empty folder carries them under no headline.
        let blank = found_with(
            &ProjectMap::default(),
            Reading::NotAsked,
            std::slice::from_ref(&board),
        );
        assert!(blank.headline.is_empty());
        assert_eq!(blank.suggestions, [board]);
        // And never more than the most shown.
        let many: Vec<Suggestion> = (0..MAX_SUGGESTIONS + 2)
            .map(|n| Suggestion::from_agent(&format!("Panel {n}"), "Why."))
            .collect();
        let found = found_with(&game(), Reading::NotAsked, &many);
        assert_eq!(found.suggestions, many[..MAX_SUGGESTIONS]);
    }

    #[test]
    fn suggestions_stop_at_the_most_shown() {
        let of = |domain: &str| DomainFinding {
            domain: domain.to_string(),
            evidence: Vec::new(),
        };
        let map = ProjectMap {
            domains: vec![of("game"), of("music")],
            ..game()
        };
        let found = found(&map, Reading::NotAsked);
        assert_eq!(found.suggestions.len(), MAX_SUGGESTIONS);
    }
}
