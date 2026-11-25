//! The project map: what a project is, found by reading it.
//!
//! Before PolyWright sets up a project that already has files, its explorer
//! reads the whole project and writes a [`ProjectMap`]: the kind of work it
//! is (its [domains], each with its evidence), its structure (each
//! top folder, what it holds, by type and count), how its work is done (the
//! commands that build, run, test or export it), its docs and conventions,
//! the tools it already uses (an editing app's project files, a game
//! engine, CI, version control), the kinds of things it keeps with their
//! real patterns on disk, and what the files can't answer.
//!
//! It is made in two passes. [`scan()`] walks every folder and counts every
//! file without reading any, and [`ProjectMap::scanned`] turns that into a
//! first map: the counts, the domains, the tools and the candidate kinds
//! the files show by themselves. The explorer agent then reads the files
//! that matter and hands back its own map, which [`ProjectMap::explored`]
//! merges in: what it read says what things mean, and the scan's counts and
//! the disk stay the authority on what is there.
//!
//! The map is kept with the project's local state
//! ([`PROJECT_MAP_FILE`]) and handed to the creator's interview, the agent
//! creator and the specialists that work in the project, so none of them
//! has to read the project from scratch.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use leviath_core::mime::MimeRegistry;
use panel_spec::path::glob_matches;
use serde::{Deserialize, Serialize};

use crate::MARKER_DIR;
use crate::evidence::{PROJECT_FILES, VcsKind};
use crate::kind::{KindCatalog, KindId, Layout, adopt};

pub mod domains;
pub mod scan;

pub use scan::{Scan, scan, scan_at_most};

/// The map's file, relative to `.polywright/`: on this machine only.
pub const PROJECT_MAP_FILE: &str = "local/project-map.json";

/// How many of an area's types the map lists, the most common first.
pub const AREA_TYPES: usize = 6;

/// How many docs the scan lists.
pub const MAX_DOCS: usize = 12;

/// The fewest items a folder needs to be a candidate kind.
pub const MIN_CANDIDATE_ITEMS: usize = 2;

/// The fewest files of one type a flat folder needs to be a candidate kind.
pub const MIN_FLAT_FILES: usize = 3;

/// What a project is, found by reading it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectMap {
    /// What the project is and who it is for, in two or three sentences.
    pub summary: String,
    /// The kinds of work it is, the strongest first.
    pub domains: Vec<DomainFinding>,
    /// Its top folders, each with what it holds.
    pub structure: Vec<Area>,
    /// How its work is done: the commands that build, run, test or export
    /// it.
    pub workflows: Vec<WorkflowCommand>,
    /// The documents that say how it works.
    pub docs: Vec<DocNote>,
    /// How its files are named and kept, one convention each.
    pub conventions: Vec<String>,
    /// The tools it already uses.
    pub tools: Vec<ExistingTool>,
    /// The kinds of things it keeps, each with its pattern on disk.
    pub kinds: Vec<CandidateKind>,
    /// What the files can't answer, for the user.
    pub questions: Vec<String>,
    /// Whether the explorer read it, rather than the scan alone.
    pub explored: bool,
    /// How many files and folders the scan saw, and whether it stopped
    /// before it saw them all.
    pub totals: Totals,
}

/// One kind of work a project is, with what says so.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DomainFinding {
    /// The domain's id, one of [`domains::DOMAINS`] (`film`, `software`).
    pub domain: String,
    /// What says so: files, and facts about them.
    pub evidence: Vec<String>,
}

/// One top folder of a project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Area {
    /// Its path from the project root, `.` for the files at the root.
    pub path: String,
    /// What it holds, in a sentence.
    pub holds: String,
    /// How many files it has, at any depth.
    pub files: usize,
    /// How many folders it has, at any depth.
    pub folders: usize,
    /// Its most common types, the most common first.
    pub types: Vec<TypeCount>,
}

/// How many files of one type an area has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TypeCount {
    /// The mime type, or `.<ext>` when no mime type claims the extension.
    pub mime: String,
    /// How many.
    pub count: usize,
}

/// One command the project's work runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkflowCommand {
    /// What it is for: `build`, `run`, `test`, `lint`, `export`, `deploy`
    /// or another word.
    pub stage: String,
    /// The command, exactly as the project gives it.
    pub command: String,
    /// Where the project gives it, such as `CONTRIBUTING.md:12`.
    pub source: String,
}

/// One document of a project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocNote {
    /// Its path.
    pub path: String,
    /// What it says, in a sentence; empty until it is read.
    pub about: String,
}

/// One tool a project already uses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExistingTool {
    /// What it is called, such as `Final Cut Pro` or `git`.
    pub name: String,
    /// What it is: `version control`, `ci`, `project file` (an app's own
    /// files, such as an editing app's project), or another word.
    pub kind: String,
    /// The file that shows it.
    pub evidence: String,
}

/// A kind of thing a project keeps, with its pattern on disk.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CandidateKind {
    /// Its id, as a kind's.
    pub id: String,
    /// The name people see.
    pub name: String,
    /// What it is, in a sentence.
    pub description: String,
    /// The folder its items are in.
    pub folder: String,
    /// The glob whose every match is one of its items, as a layout's
    /// `discover` ([`crate::kind::adopt`]).
    pub discover: Option<String>,
    /// Its parts: the files of each item each slot takes.
    pub parts: Vec<CandidatePart>,
    /// How many items it has on disk.
    pub count: usize,
}

/// One slot of a [`CandidateKind`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CandidatePart {
    /// The slot's name.
    pub slot: String,
    /// The item's files it takes, as a glob relative to the item's folder.
    pub glob: String,
    /// The mime patterns its files have.
    pub accepts: Vec<String>,
}

/// How much a scan saw.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Totals {
    /// Files.
    pub files: usize,
    /// Folders.
    pub folders: usize,
    /// Whether it stopped before it saw them all.
    pub truncated: bool,
}

impl ProjectMap {
    /// The map the scan alone shows, with the file types `registry` knows.
    pub fn scanned(scan: &Scan, registry: &MimeRegistry) -> Self {
        Self {
            domains: domains::classify(scan),
            structure: areas(scan, registry),
            docs: docs(scan),
            tools: tools(scan),
            kinds: candidates(scan, registry),
            totals: Totals {
                files: scan.files.len(),
                folders: scan.folders,
                truncated: scan.truncated,
            },
            ..Self::default()
        }
    }

    /// Whether the project has anything in it to read.
    pub fn is_empty(&self) -> bool {
        self.totals.files == 0
    }

    /// Whether its domains call for version control: one of them is code.
    pub fn is_code(&self) -> bool {
        domains::any_code(&self.domains)
    }

    /// This map, the scan's, with the explorer's `report` of the project
    /// at `root` merged in. The report says what things mean: the summary,
    /// what each area holds, the workflows, docs, conventions and
    /// questions, and the kinds worth keeping. The scan stays the authority
    /// on what is there: every area it saw is kept with its counts, and a
    /// kind is kept only when its pattern finds items on disk, counted.
    pub fn explored(self, report: Self, root: &Path) -> Self {
        let mut domains = report.domains;
        for found in self.domains {
            if !domains.iter().any(|known| known.domain == found.domain) {
                domains.push(found);
            }
        }
        let mut structure = self.structure;
        for area in &mut structure {
            if let Some(read) = report
                .structure
                .iter()
                .find(|read| same_path(&read.path, &area.path))
            {
                area.holds.clone_from(&read.holds);
            }
        }
        let mut docs = report.docs;
        for doc in self.docs {
            if !docs.iter().any(|read| read.path == doc.path) {
                docs.push(doc);
            }
        }
        let mut tools = self.tools;
        for tool in report.tools {
            if !tools
                .iter()
                .any(|known| known.name.eq_ignore_ascii_case(&tool.name))
            {
                tools.push(tool);
            }
        }
        Self {
            summary: report.summary,
            domains,
            structure,
            workflows: report.workflows,
            docs,
            conventions: report.conventions,
            tools,
            kinds: report
                .kinds
                .into_iter()
                .filter_map(|kind| on_disk(kind, root))
                .collect(),
            questions: report.questions,
            explored: true,
            totals: self.totals,
        }
    }

    /// The map as an agent reads it, with what each of its domains'
    /// profiles says to suggest and to leave out.
    pub fn text(&self) -> String {
        let mut lines = Vec::new();
        if !self.summary.trim().is_empty() {
            lines.push(format!("What it is: {}", self.summary.trim()));
        }
        lines.push(match self.domains.is_empty() {
            true => "Domains: none the files show yet.".to_string(),
            false => format!("Domains, strongest first: {}", self.domain_words()),
        });
        // What a profile leaves out is source control and builds: never for a
        // project that is code as well.
        let code = self.is_code();
        for profile in self
            .domains
            .iter()
            .filter_map(|found| domains::profile(&found.domain))
        {
            lines.push(format!(
                "For {} work, suggest panels for {}; and agents for {}.",
                profile.name, profile.panels, profile.agents
            ));
            if !code && !profile.avoid.is_empty() {
                lines.push(format!(
                    "For {} work, leave out {}.",
                    profile.name, profile.avoid
                ));
            }
        }
        let Totals {
            files,
            folders,
            truncated,
        } = self.totals;
        let cut = if truncated { ", and stopped there" } else { "" };
        lines.push(format!(
            "\nStructure ({files} files in {folders} folders{cut}):"
        ));
        lines.extend(self.structure.iter().map(area_line));
        section(
            &mut lines,
            "Workflows",
            self.workflows
                .iter()
                .map(|w| format!("- {}: `{}` ({})", w.stage, w.command, w.source)),
        );
        section(
            &mut lines,
            "Docs",
            self.docs.iter().map(|doc| match doc.about.is_empty() {
                true => format!("- {}", doc.path),
                false => format!("- {}: {}", doc.path, doc.about),
            }),
        );
        section(
            &mut lines,
            "Conventions",
            self.conventions.iter().map(|c| format!("- {c}")),
        );
        section(
            &mut lines,
            "Tools it uses",
            self.tools
                .iter()
                .map(|tool| format!("- {} ({}, {})", tool.name, tool.kind, tool.evidence)),
        );
        section(
            &mut lines,
            "Candidate kinds, with their patterns on disk",
            self.kinds.iter().map(kind_line),
        );
        section(
            &mut lines,
            "Open questions",
            self.questions.iter().map(|q| format!("- {q}")),
        );
        let source = match self.explored {
            true => "Read by PolyWright's explorer.",
            false => "Counted by PolyWright's scan; no file was read.",
        };
        lines.push(format!("\n{source}"));
        lines.join("\n")
    }

    /// The domains, with their evidence, in words.
    fn domain_words(&self) -> String {
        let words: Vec<String> = self
            .domains
            .iter()
            .map(|found| match found.evidence.is_empty() {
                true => found.domain.clone(),
                false => format!("{} ({})", found.domain, found.evidence.join("; ")),
            })
            .collect();
        words.join(", ")
    }
}

/// The map kept for the project at `root`, if one was saved and reads.
pub fn load(root: &Path) -> Option<ProjectMap> {
    let text = std::fs::read_to_string(root.join(MARKER_DIR).join(PROJECT_MAP_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Keep `map` for the project at `root`. Nothing is written, and `false`
/// returned, while the project has no `.polywright/` yet: making it is
/// the user's choice.
pub fn save(root: &Path, map: &ProjectMap) -> std::io::Result<bool> {
    let dir = root.join(MARKER_DIR);
    if !dir.is_dir() {
        return Ok(false);
    }
    // Strings, numbers and lists: nothing in it can fail.
    let text = serde_json::to_string_pretty(map).expect("a project map always serializes");
    crate::files::write_atomic(&dir.join(PROJECT_MAP_FILE), text.as_bytes()).map(|()| true)
}

/// Whether two area paths name the same folder, with or without a
/// trailing `/`.
fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// `lines`, with a section headed `title` holding `items` when there are
/// any.
fn section(lines: &mut Vec<String>, title: &str, items: impl Iterator<Item = String>) {
    let items: Vec<String> = items.collect();
    if !items.is_empty() {
        lines.push(format!("\n{title}:"));
        lines.extend(items);
    }
}

/// An area in a line.
fn area_line(area: &Area) -> String {
    let types: Vec<String> = area
        .types
        .iter()
        .map(|count| format!("{} {}", count.mime, count.count))
        .collect();
    let holds = match area.holds.is_empty() {
        true => String::new(),
        false => format!(": {}", area.holds),
    };
    format!(
        "- {}: {} files, {} folders [{}]{holds}",
        area.path,
        area.files,
        area.folders,
        types.join(", ")
    )
}

/// A candidate kind in a line.
fn kind_line(kind: &CandidateKind) -> String {
    let parts: Vec<String> = kind
        .parts
        .iter()
        .map(|part| {
            format!(
                "{} = {:?} [{}]",
                part.slot,
                part.glob,
                part.accepts.join(", ")
            )
        })
        .collect();
    let found = match &kind.discover {
        Some(discover) => format!("discover {discover:?}"),
        None => format!("folder {:?}", kind.folder),
    };
    format!(
        "- {} \"{}\": {found}, {} on disk; parts {}. {}",
        kind.id,
        kind.name,
        kind.count,
        parts.join(", "),
        kind.description
    )
}

/// What `name`'s type is: its mime type, `.<ext>`, or `(no extension)`.
fn type_of(name: &str, registry: &MimeRegistry) -> String {
    match registry.from_name(name) {
        Some(mime) => mime.as_str().to_string(),
        None => match name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) {
            Some((_, ext)) => format!(".{}", ext.to_ascii_lowercase()),
            None => "(no extension)".to_string(),
        },
    }
}

/// `counts`, the most common first, then by name, at most `limit`.
fn top(counts: BTreeMap<String, usize>, limit: usize) -> Vec<TypeCount> {
    let mut counts: Vec<TypeCount> = counts
        .into_iter()
        .map(|(mime, count)| TypeCount { mime, count })
        .collect();
    counts.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.mime.cmp(&b.mime)));
    counts.truncate(limit);
    counts
}

/// An area being counted: its files, its folders, and its files by type.
type Tally = (usize, BTreeSet<String>, BTreeMap<String, usize>);

/// The project's top folders, and the files at its root as `.`.
fn areas(scan: &Scan, registry: &MimeRegistry) -> Vec<Area> {
    let mut areas: BTreeMap<String, Tally> = BTreeMap::new();
    for path in &scan.files {
        let (area, inner) = path.split_once('/').unwrap_or((".", path));
        let entry = areas.entry(area.to_string()).or_default();
        entry.0 += 1;
        if let Some((folders, _)) = inner.rsplit_once('/') {
            let mut at = String::new();
            for part in folders.split('/') {
                at = match at.is_empty() {
                    true => part.to_string(),
                    false => format!("{at}/{part}"),
                };
                entry.1.insert(at.clone());
            }
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        *entry.2.entry(type_of(name, registry)).or_default() += 1;
    }
    areas
        .into_iter()
        .map(|(path, (files, folders, types))| Area {
            path,
            holds: String::new(),
            files,
            folders: folders.len(),
            types: top(types, AREA_TYPES),
        })
        .collect()
}

/// The documents that say how the project works: the notes at its root,
/// then what is in `docs/`.
fn docs(scan: &Scan) -> Vec<DocNote> {
    const NOTES: [&str; 10] = [
        "readme",
        "contributing",
        "architecture",
        "agents",
        "claude",
        "design",
        "notes",
        "plan",
        "outline",
        "summary",
    ];
    let root = scan.files.iter().filter(|path| {
        let stem = path.split('.').next().unwrap_or(path).to_ascii_lowercase();
        !path.contains('/') && NOTES.contains(&stem.as_str())
    });
    let docs = scan
        .files
        .iter()
        .filter(|path| path.starts_with("docs/") && path.to_ascii_lowercase().ends_with(".md"));
    root.chain(docs)
        .take(MAX_DOCS)
        .map(|path| DocNote {
            path: path.clone(),
            about: String::new(),
        })
        .collect()
}

/// The tools the scan shows: version control, CI, and the apps whose
/// project files are there ([`PROJECT_FILES`]).
fn tools(scan: &Scan) -> Vec<ExistingTool> {
    let tool = |name: &str, kind: &str, evidence: &str| ExistingTool {
        name: name.to_string(),
        kind: kind.to_string(),
        evidence: evidence.to_string(),
    };
    let mut tools: Vec<ExistingTool> = Vec::new();
    for vcs in VcsKind::ALL {
        if scan.hidden.iter().any(|path| path == vcs.marker()) {
            tools.push(tool(vcs.name(), "version control", vcs.marker()));
        }
    }
    const CI: [(&str, &str); 5] = [
        (".github/workflows/", "GitHub Actions"),
        (".gitlab-ci.yml", "GitLab CI"),
        (".circleci/", "CircleCI"),
        (".buildkite/", "Buildkite"),
        ("azure-pipelines.yml", "Azure Pipelines"),
    ];
    let everything: Vec<&String> = scan.hidden.iter().chain(&scan.files).collect();
    for (start, name) in CI {
        if let Some(path) = everything.iter().find(|path| path.starts_with(start)) {
            tools.push(tool(name, "ci", path));
        }
    }
    for (pattern, word) in PROJECT_FILES {
        let known = tools.iter().any(|known| known.name == word);
        let found = scan.files.iter().find(|path| match pattern.contains('/') {
            true => glob_matches(pattern, path),
            false => domains::marks(pattern, path),
        });
        if let Some(path) = found.filter(|_| !known) {
            tools.push(tool(word, "project file", path));
        }
    }
    tools
}

/// `raw`, a folder's name, as a kind's id in the singular: `crates` is
/// `crate`. `None` when nothing usable is left.
fn kind_id(raw: &str) -> Option<String> {
    let lower = adopt::item_id(raw).to_ascii_lowercase();
    let single = match lower.strip_suffix('s') {
        Some(stem) if stem.len() >= 3 && !stem.ends_with('s') => stem.to_string(),
        _ => lower,
    };
    KindId::new(&single).ok().map(|id| id.to_string())
}

/// `id` as a name people see: `level_pack` is `Level pack`.
fn kind_name(id: &str) -> String {
    let words = id.replace(['-', '_'], " ");
    let mut chars = words.chars();
    chars
        .next()
        .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

/// The candidate kinds the scan shows on its own:
///
/// - a folder (at most two deep) whose subfolders mostly hold a file of the
///   same name is a kind whose items are those subfolders, found by that
///   file (`crates/*/Cargo.toml`): a manifest one of the domains marks
///   projects with, or, in a top folder, any file (`levels/*/level.json`);
/// - a folder whose files are mostly one family of media (video, audio,
///   pictures, 3D models) or Markdown is a kind whose items are those
///   files (`footage/*`).
fn candidates(scan: &Scan, registry: &MimeRegistry) -> Vec<CandidateKind> {
    let mut kinds: Vec<CandidateKind> = Vec::new();
    for kind in folder_items(scan, registry)
        .into_iter()
        .chain(file_items(scan, registry))
    {
        // A core kind (task, agent, panel) is PolyWright's own, never a project's.
        let core = KindCatalog::is_core(&kind.id);
        if !core && !kinds.iter().any(|known| known.id == kind.id) {
            kinds.push(kind);
        }
    }
    kinds
}

/// The folders whose subfolders are items, found by a file they share.
fn folder_items(scan: &Scan, registry: &MimeRegistry) -> Vec<CandidateKind> {
    // For each folder: its subfolders, and which of them hold each name.
    let mut subfolders: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut shared: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    for path in &scan.files {
        let Some((dir, name)) = path.rsplit_once('/') else {
            continue;
        };
        let Some((parent, child)) = dir.rsplit_once('/') else {
            continue;
        };
        if parent.split('/').count() > 2 {
            continue;
        }
        subfolders.entry(parent).or_default().insert(child);
        shared.entry((parent, name)).or_default().insert(child);
    }
    let marker = |name: &str| {
        domains::DOMAINS.iter().any(|domain| {
            domain
                .markers
                .iter()
                .any(|pattern| domains::marks(pattern, name))
        })
    };
    let mut best: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
    for ((parent, name), holders) in &shared {
        let count = holders.len();
        // A manifest marks an item anywhere; another shared file only in a
        // top folder (`levels/*/level.json`), not deep in code
        // (`src/*/tests.rs`).
        let telling = marker(name) || !parent.contains('/');
        let enough =
            telling && count >= MIN_CANDIDATE_ITEMS && count * 2 >= subfolders[parent].len();
        let better = best.get(parent).is_none_or(|(held, most)| {
            count > *most || (count == *most && marker(name) && !marker(held))
        });
        if enough && better {
            best.insert(parent, (name, count));
        }
    }
    best.into_iter()
        .filter_map(|(parent, (name, count))| {
            let id = kind_id(parent.rsplit('/').next().unwrap_or(parent))?;
            let slot = match marker(name) {
                true => "manifest".to_string(),
                false => {
                    adopt::item_id(name.split('.').next().unwrap_or(name)).to_ascii_lowercase()
                }
            };
            Some(CandidateKind {
                name: kind_name(&id),
                description: format!("Each folder in {parent}/ that has its own {name}."),
                folder: parent.to_string(),
                discover: Some(format!("{parent}/*/{name}")),
                parts: vec![CandidatePart {
                    slot,
                    glob: name.to_string(),
                    accepts: vec![type_of(name, registry)],
                }],
                count,
                id,
            })
        })
        .collect()
}

/// The folders whose files are items, mostly of one family.
fn file_items(scan: &Scan, registry: &MimeRegistry) -> Vec<CandidateKind> {
    let mut folders: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for path in &scan.files {
        if let Some((dir, name)) = path
            .rsplit_once('/')
            .filter(|(dir, _)| dir.split('/').count() <= 2)
        {
            folders
                .entry(dir)
                .or_default()
                .push(type_of(name, registry));
        }
    }
    let family = |mime: &str| match mime.split_once('/') {
        Some((family @ ("video" | "audio" | "image" | "model"), _)) => Some(format!("{family}/*")),
        _ if mime == "text/markdown" => Some(mime.to_string()),
        _ => None,
    };
    let slot = |accepts: &str| match accepts {
        "video/*" => "clip",
        "audio/*" => "audio",
        "image/*" => "picture",
        "model/*" => "model",
        _ => "text",
    };
    folders
        .into_iter()
        .filter_map(|(dir, types)| {
            let mut families: BTreeMap<String, usize> = BTreeMap::new();
            for found in types.iter().filter_map(|mime| family(mime)) {
                *families.entry(found).or_default() += 1;
            }
            let (accepts, count) = families.into_iter().max_by_key(|(_, count)| *count)?;
            let mostly = count >= MIN_FLAT_FILES && count * 5 >= types.len() * 4;
            let id = kind_id(dir.rsplit('/').next().unwrap_or(dir)).filter(|_| mostly)?;
            Some(CandidateKind {
                name: kind_name(&id),
                description: format!("Each file in {dir}/."),
                folder: dir.to_string(),
                discover: Some(format!("{dir}/*")),
                parts: vec![CandidatePart {
                    slot: slot(&accepts).to_string(),
                    glob: "{id}.*".to_string(),
                    accepts: vec![accepts],
                }],
                count,
                id,
            })
        })
        .collect()
}

/// `kind`, an explorer's candidate, when its pattern finds items in the
/// project at `root`, with how many; `None` when its id can't name a kind,
/// its pattern is not usable or finds nothing, or its folder is not there.
fn on_disk(mut kind: CandidateKind, root: &Path) -> Option<CandidateKind> {
    KindId::new(&kind.id).ok()?;
    let parts = kind
        .parts
        .iter()
        .map(|part| (part.slot.clone(), part.glob.clone()));
    let layout = Layout {
        discover: kind.discover.clone(),
        parts: parts.collect(),
        ..Layout::new(&kind.folder, "{id}/{slot}.{ext}")
    };
    kind.count = match &kind.discover {
        Some(_) => layout
            .check()
            .ok()
            .map(|()| layout.discover_items(root).len())?,
        None => {
            let folder = root.join(&kind.folder);
            let shown = !kind.folder.trim().is_empty() && folder.is_dir();
            shown.then(|| std::fs::read_dir(&folder).map_or(0, Iterator::count))?
        }
    };
    (kind.count > 0).then_some(kind)
}

#[cfg(test)]
mod tests;
