//! Domain profiles: what kind of work a project is, as data.
//!
//! A project's domain decides what setup shows and suggests: a film edit
//! gets a footage library, a cut list and export presets, and no source
//! control; a Rust workspace gets its crates and its build. Each profile is
//! a row of [`DOMAINS`], not a branch in code: the files that say a project
//! is of the domain, and what PolyWright's agents should and shouldn't
//! suggest for it. Adding a domain is adding a row.
//!
//! [`classify`] reads a [`Scan`] against the table: a domain counts when
//! one of its marker files is there (a `project.godot`, an `.fcpxml`), or
//! when its files make up a real share of the project. Weak signals (a
//! README in a Rust workspace) don't outvote strong ones.

use std::collections::BTreeMap;

use super::{DomainFinding, Scan};

/// One kind of work, and what setup shows and suggests for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomainProfile {
    /// Its id, such as `film`.
    pub id: &'static str,
    /// What it is called, such as `film and video`.
    pub name: &'static str,
    /// Whether its projects are code, so version control is worth showing
    /// and asking about.
    pub code: bool,
    /// The files that say a project is of this domain: a file's name
    /// anywhere in the project, `*.<ext>` for any file with that extension,
    /// or a path from the project's root.
    pub markers: &'static [&'static str],
    /// The extensions (lowercase, without the dot) of the files its
    /// projects are mostly made of.
    pub extensions: &'static [&'static str],
    /// The panels worth suggesting for it.
    pub panels: &'static str,
    /// The agents worth suggesting for it.
    pub agents: &'static str,
    /// What not to suggest for it.
    pub avoid: &'static str,
    /// The panels offered for it before any model has read the project:
    /// each one's title, and what it shows.
    pub starters: &'static [(&'static str, &'static str)],
}

/// How much one marker file counts, against one file of the domain's
/// extensions.
pub const MARKER_WEIGHT: usize = 10;

/// The fewest files of a domain's extensions that count without a marker.
pub const MIN_FILES: usize = 3;

/// The smallest share of the project's files, in percent, a domain's
/// extensions must have to count without a marker.
pub const MIN_SHARE_PERCENT: usize = 20;

/// The smallest score, in percent of the leading domain's, another domain
/// needs to be listed beside it.
pub const MIN_SCORE_PERCENT: usize = 25;

/// Every domain PolyWright knows, most specific first.
pub const DOMAINS: [DomainProfile; 7] = [
    DomainProfile {
        id: "game",
        name: "game",
        code: true,
        markers: &[
            "project.godot",
            "*.uproject",
            "ProjectSettings/ProjectVersion.txt",
            "*.unity",
            "*.ldtk",
            "*.tmx",
        ],
        extensions: &[
            "tscn", "tres", "gd", "unity", "prefab", "uasset", "umap", "tmx",
        ],
        panels: "a level or map editor, a sprite and asset board, a playtest or live view of the \
                 running game, and a Run button for each of its build and run commands \
                 (check-runner)",
        agents: "sprite and tile artists, a level designer, sound effects and music, and a coder \
                 for gameplay",
        avoid: "",
        starters: &[
            (
                "Level editor",
                "Lay out and edit the game's levels or maps.",
            ),
            (
                "Sprite and asset board",
                "Every sprite and asset, side by side.",
            ),
            (
                "Run and build buttons",
                "A button for each of the game's build and run commands.",
            ),
        ],
    },
    DomainProfile {
        id: "film",
        name: "film and video",
        code: false,
        markers: &[
            "*.fcpxml",
            "*.fcpbundle",
            "*.prproj",
            "*.drp",
            "*.kdenlive",
            "*.aep",
            "*.otio",
            "*.edl",
        ],
        extensions: &[
            "mov", "mp4", "mxf", "m4v", "mkv", "avi", "braw", "r3d", "srt",
        ],
        panels: "a footage library (clips with their takes and notes), a cut list or timeline of \
                 the edit, a shot list, and export presets with the renders they made",
        agents: "a logger that tags and describes footage, an editor's assistant that drafts cut \
                 lists, captions and subtitles, and a render step that exports with a command \
                 such as ffmpeg when it is installed",
        avoid: "source control, branches, commits, code review, builds and tests",
        starters: &[
            ("Footage library", "The clips, with their takes and notes."),
            ("Cut list", "The edit as a cut list or timeline."),
            ("Shot list", "Each shot, with where it stands."),
        ],
    },
    DomainProfile {
        id: "music",
        name: "music and audio",
        code: false,
        markers: &[
            "*.als", "*.logicx", "*.flp", "*.rpp", "*.aup3", "*.ptx", "*.cpr", "*.band", "*.mscz",
            "*.sib",
        ],
        extensions: &[
            "wav", "aif", "aiff", "flac", "mp3", "mid", "midi", "ogg", "m4a",
        ],
        panels: "a sound library of takes and stems, a track list with each track's status, and \
                 mix and master exports",
        agents: "a session organiser that names and tags takes, a lyric and arrangement helper, \
                 and a mixdown or mastering step that runs a command when one is installed",
        avoid: "source control, branches, commits, code review, builds and tests",
        starters: &[
            ("Sound library", "The takes and stems, playable in place."),
            ("Track list", "Each track, with its status."),
            (
                "Mix and master exports",
                "The exports, with what made them.",
            ),
        ],
    },
    DomainProfile {
        id: "visual_art",
        name: "visual art and design",
        code: false,
        markers: &[
            "*.psd",
            "*.kra",
            "*.xcf",
            "*.afdesign",
            "*.afphoto",
            "*.sketch",
            "*.fig",
            "*.blend",
            "*.ai",
            "*.procreate",
        ],
        extensions: &[
            "png", "jpg", "jpeg", "svg", "tif", "tiff", "webp", "psd", "kra", "blend", "glb",
            "gltf", "obj", "fbx",
        ],
        panels: "a gallery of the work with its versions, a mood or reference board, and the \
                 exports at each size",
        agents: "an illustrator or 3D artist that makes and varies pieces, and an export step \
                 that sizes and converts them",
        avoid: "source control, branches, commits, code review, builds and tests",
        starters: &[
            ("Gallery", "The work, with its versions."),
            (
                "Reference board",
                "Mood and reference pictures in one place.",
            ),
            ("Exports", "The exports at each size."),
        ],
    },
    DomainProfile {
        id: "research",
        name: "research and data",
        code: false,
        markers: &[
            "*.ipynb",
            "*.Rproj",
            "DESCRIPTION",
            "_quarto.yml",
            "*.bib",
            "*.qgz",
        ],
        extensions: &[
            "ipynb", "csv", "tsv", "parquet", "r", "rmd", "qmd", "bib", "h5",
        ],
        panels: "the datasets with what each holds, the analyses and their results, figures, and \
                 the sources read",
        agents: "a reader that summarises sources, an analyst that runs the notebooks or \
                 scripts, and a writer for the report",
        avoid: "",
        starters: &[
            ("Datasets", "Each dataset, with what it holds."),
            (
                "Analyses and results",
                "The analyses, with their results and figures.",
            ),
            ("Sources", "The sources read, with notes on each."),
        ],
    },
    DomainProfile {
        id: "software",
        name: "software",
        code: true,
        markers: &polywright_context::walk::SOFTWARE_MARKERS,
        extensions: &[
            "rs", "py", "js", "mjs", "ts", "tsx", "jsx", "go", "java", "kt", "c", "h", "cc", "cpp",
            "hpp", "cs", "swift", "rb", "php", "ex", "exs", "dart", "scala", "lua", "zig", "sh",
        ],
        panels: "its parts (crates, packages or modules) with what each does, the tests with \
                 their latest results, and the build and lint checks (check-runner)",
        agents: "the built-in coder and investigator; a project agent only for work they don't \
                 cover",
        avoid: "item tables, item editors and sample rows: a software project keeps no kinds \
                or items unless it has real records or assets",
        starters: &[
            (
                "Project parts",
                "Its crates, packages or modules, with what each does.",
            ),
            ("Tests", "The tests, with their latest results."),
            (
                "Build and lint checks",
                "A button for each of the project's checks.",
            ),
        ],
    },
    DomainProfile {
        id: "writing",
        name: "writing",
        code: false,
        markers: &[
            "book.toml",
            "SUMMARY.md",
            "*.scriv",
            "*.fountain",
            "*.fdx",
            "*.tex",
            "*.typ",
        ],
        extensions: &[
            "md", "markdown", "txt", "docx", "odt", "rtf", "fountain", "fdx", "tex", "typ",
        ],
        panels: "the manuscript's chapters or scenes with their status, an outline, characters \
                 and notes, and the exported drafts",
        agents: "an editor that reviews chapters, a continuity checker, and an export step that \
                 builds the book or script",
        avoid: "source control, branches, commits, code review, builds and tests",
        starters: &[
            ("Manuscript", "The chapters or scenes, with their status."),
            ("Outline", "The outline, beside the draft."),
            (
                "Characters and notes",
                "The cast and the notes kept on them.",
            ),
        ],
    },
];

/// The profile with id `id`, if there is one.
pub fn profile(id: &str) -> Option<&'static DomainProfile> {
    DOMAINS.iter().find(|domain| domain.id == id)
}

/// The profile `text` names, such as a proposal's kind of project ("a 2D
/// platformer game", "a short film"): the first whose id or a word of its
/// name is one of `text`'s words, most specific first.
pub fn named(text: &str) -> Option<&'static DomainProfile> {
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    DOMAINS.iter().find(|domain| {
        let mut names = domain
            .name
            .split(' ')
            .filter(|word| word.len() > 3)
            .chain(std::iter::once(domain.id));
        names.any(|name| words.iter().any(|word| word == name))
    })
}

/// Whether `pattern`, one of a profile's markers, names the file at `path`
/// (relative to the project root).
pub fn marks(pattern: &str, path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    match pattern.strip_prefix("*.") {
        Some(ext) => name
            .rsplit_once('.')
            .is_some_and(|(stem, own)| !stem.is_empty() && own.eq_ignore_ascii_case(ext)),
        None if pattern.contains('/') => path == pattern,
        None => name == pattern,
    }
}

/// The domains `scan` shows, each with its evidence. A domain one of its
/// marker files says is always listed, ahead of those its files' share
/// alone suggests: a Godot game with hundreds of sprites is a game first,
/// and art after. Each group is strongest first, and a share-only domain
/// is listed only when it scores [`MIN_SCORE_PERCENT`] of the strongest.
pub fn classify(scan: &Scan) -> Vec<DomainFinding> {
    let total = scan.extensions.values().sum::<usize>().max(1);
    let mut scored: Vec<(bool, usize, DomainFinding)> = DOMAINS
        .iter()
        .filter_map(|domain| {
            let marked: Vec<&String> = scan
                .files
                .iter()
                .filter(|path| domain.markers.iter().any(|pattern| marks(pattern, path)))
                .collect();
            let files: usize = domain
                .extensions
                .iter()
                .filter_map(|ext| scan.extensions.get(*ext))
                .sum();
            let share = files * 100 / total;
            let counts = !marked.is_empty() || (files >= MIN_FILES && share >= MIN_SHARE_PERCENT);
            counts.then(|| {
                let mut evidence: Vec<String> =
                    marked.iter().take(3).map(|p| (*p).clone()).collect();
                if files > 0 {
                    evidence.push(format!("{files} of its {total} files are {}", domain.name));
                }
                let finding = DomainFinding {
                    domain: domain.id.to_string(),
                    evidence,
                };
                let score = marked.len() * MARKER_WEIGHT + files;
                (!marked.is_empty(), score, finding)
            })
        })
        .collect();
    scored.sort_by_key(|(marked, score, _)| std::cmp::Reverse((*marked, *score)));
    let top = scored.iter().map(|(_, score, _)| *score).max().unwrap_or(0);
    scored
        .into_iter()
        .filter(|(marked, score, _)| *marked || score * 100 >= top * MIN_SCORE_PERCENT)
        .map(|(_, _, finding)| finding)
        .collect()
}

/// Whether any of `domains` is code, so version control is worth showing
/// and asking about.
pub fn any_code(domains: &[DomainFinding]) -> bool {
    domains
        .iter()
        .filter_map(|finding| profile(&finding.domain))
        .any(|domain| domain.code)
}

/// How many files of each extension `paths` has, lowercase, without the
/// dot; a file with none is left out.
pub(super) fn extension_counts<'a>(
    paths: impl Iterator<Item = &'a String>,
) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for path in paths {
        let name = path.rsplit('/').next().unwrap_or(path);
        if let Some((_, ext)) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) {
            *counts.entry(ext.to_ascii_lowercase()).or_default() += 1;
        }
    }
    counts
}
