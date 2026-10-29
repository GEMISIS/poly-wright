//! What the user's machine and their other projects say about how they like
//! to work.
//!
//! PolyWright recommends nothing out of habit. Before the Project Creator
//! proposes version control or any tool (and, for software, a stack, a
//! package manager or a test runner), it looks at the evidence: whether the
//! folder already sits in a repository, what the user's other projects use,
//! whether git knows who they are, and which tools are installed. Then it
//! decides whether the thing is needed at all, and asks only when it is.
//!
//! Everything here reads the disk, so it runs on the worker. It never runs
//! a program: tools are found by looking along `PATH` and in the folders
//! programs are installed in ([`crate::programs`]), and the git identity
//! by reading git's global configuration files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::MARKER_DIR;
use crate::manifest::ProjectManifest;
use crate::programs;
use crate::store::MANIFEST_FILE;

/// Where to look, beyond the project itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Surroundings {
    /// The user's home folder, where git keeps its global configuration.
    pub home: Option<PathBuf>,
    /// The folder the user keeps their projects in.
    pub projects: PathBuf,
    /// The folders `PATH` lists, where installed tools are found.
    pub path: Vec<PathBuf>,
    /// The folders programs are installed in beyond `PATH`, app bundles
    /// among them ([`crate::programs::install_folders`]).
    pub apps: Vec<PathBuf>,
}

/// A version control system, by the folder it keeps beside the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VcsKind {
    /// git, with `.git`.
    Git,
    /// Jujutsu, with `.jj`.
    Jujutsu,
    /// Mercurial, with `.hg`.
    Mercurial,
    /// Subversion, with `.svn`.
    Subversion,
}

impl VcsKind {
    /// Every kind, in the order a folder is checked for them.
    pub const ALL: [Self; 4] = [Self::Git, Self::Jujutsu, Self::Mercurial, Self::Subversion];

    /// What it is called.
    pub fn name(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Jujutsu => "Jujutsu",
            Self::Mercurial => "Mercurial",
            Self::Subversion => "Subversion",
        }
    }

    /// The folder it keeps in a working copy's root.
    pub fn marker(self) -> &'static str {
        match self {
            Self::Git => ".git",
            Self::Jujutsu => ".jj",
            Self::Mercurial => ".hg",
            Self::Subversion => ".svn",
        }
    }
}

/// The files that give a project's kind and tools away, and the word each
/// one stands for: language manifests and lockfiles for software, and the
/// project files of writing, research, data, design, music, video and game
/// tools. A name is a path from the project's root; `*.ext` is any file or
/// folder at the root with that extension (macOS keeps a Logic or
/// Scrivener project as a folder), in any letter case.
pub const PROJECT_FILES: [(&str, &str); 61] = [
    ("Cargo.toml", "Rust"),
    ("package.json", "JavaScript"),
    ("tsconfig.json", "TypeScript"),
    ("pyproject.toml", "Python"),
    ("requirements.txt", "Python"),
    ("go.mod", "Go"),
    ("Gemfile", "Ruby"),
    ("pom.xml", "Java"),
    ("build.gradle", "Java"),
    ("build.gradle.kts", "Kotlin"),
    ("Package.swift", "Swift"),
    ("composer.json", "PHP"),
    ("pubspec.yaml", "Dart"),
    ("mix.exs", "Elixir"),
    ("CMakeLists.txt", "C/C++"),
    ("deno.json", "Deno"),
    ("package-lock.json", "npm"),
    ("pnpm-lock.yaml", "pnpm"),
    ("yarn.lock", "Yarn"),
    ("bun.lockb", "Bun"),
    ("uv.lock", "uv"),
    ("poetry.lock", "Poetry"),
    // Writing and publishing.
    ("*.tex", "LaTeX"),
    ("latexmkrc", "LaTeX"),
    (".latexmkrc", "LaTeX"),
    ("*.typ", "Typst"),
    ("_quarto.yml", "Quarto"),
    ("book.toml", "mdBook"),
    ("SUMMARY.md", "Markdown book"),
    ("*.scriv", "Scrivener"),
    ("*.fountain", "Fountain"),
    ("*.fdx", "Final Draft"),
    ("*.indd", "InDesign"),
    // Research and data.
    ("*.ipynb", "Jupyter"),
    ("*.Rproj", "R"),
    ("DESCRIPTION", "R"),
    ("*.csv", "CSV data"),
    ("data/*.csv", "CSV data"),
    ("*.qgz", "QGIS"),
    ("*.qgs", "QGIS"),
    // Design and images.
    ("*.psd", "Photoshop"),
    ("*.kra", "Krita"),
    ("*.xcf", "GIMP"),
    ("*.afdesign", "Affinity"),
    ("*.afphoto", "Affinity"),
    ("*.sketch", "Sketch"),
    ("*.fig", "Figma"),
    ("*.blend", "Blender"),
    // Music and audio.
    ("*.logicx", "Logic Pro"),
    ("*.als", "Ableton Live"),
    ("*.flp", "FL Studio"),
    ("*.rpp", "REAPER"),
    ("*.aup3", "Audacity"),
    // Video.
    ("*.fcpbundle", "Final Cut Pro"),
    ("*.fcpxml", "Final Cut Pro"),
    ("*.prproj", "Premiere Pro"),
    ("*.aep", "After Effects"),
    ("*.kdenlive", "Kdenlive"),
    // Games.
    ("project.godot", "Godot"),
    ("*.uproject", "Unreal Engine"),
    ("ProjectSettings/ProjectVersion.txt", "Unity"),
];

/// The tools looked for along `PATH`: version control, toolchains, package
/// managers and build tools, and the command-line tools of documents, data,
/// images, audio, video and games.
pub const TOOLS: [&str; 49] = [
    "git", "jj", "hg", "svn", "cargo", "rustc", "node", "npm", "pnpm", "yarn", "bun", "deno",
    "python3", "pip3", "uv", "poetry", "go", "java", "mvn", "gradle", "dotnet", "swift", "ruby",
    "bundle", "php", "composer", "dart", "flutter", "elixir", "mix", "docker", "make", "cmake",
    "just", "ffmpeg", "pandoc", "latexmk", "pdflatex", "typst", "quarto", "R", "Rscript",
    "jupyter", "blender", "inkscape", "magick", "gimp", "sox", "godot",
];

/// The most of the user's other projects looked at.
pub const MAX_OTHER_PROJECTS: usize = 50;

/// One of the user's other projects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherProject {
    /// Its folder's name.
    pub name: String,
    /// The version control it uses, if any.
    pub vcs: Vec<VcsKind>,
    /// The tools it uses: its PolyWright configuration's tools when it has
    /// one, and the languages and package managers its files give away.
    pub tools: Vec<String>,
}

/// What was found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Evidence {
    /// Version control in the project folder or a folder around it, the
    /// innermost first, with the folder it is in.
    pub here: Vec<(VcsKind, PathBuf)>,
    /// The user's other projects, by name.
    pub others: Vec<OtherProject>,
    /// Whether git has a global identity: a name or an email.
    pub git_identity: bool,
    /// The tools found along `PATH`, in [`TOOLS`]'s order.
    pub tools: Vec<&'static str>,
}

/// Look at what surrounds the project at `root`.
pub fn gather(root: &Path, surroundings: &Surroundings) -> Evidence {
    Evidence {
        here: around(root),
        others: others(root, &surroundings.projects),
        git_identity: surroundings.home.as_deref().is_some_and(git_identity),
        tools: installed(&surroundings.path, &surroundings.apps),
    }
}

/// The version control in `dir` itself.
fn kinds_in(dir: &Path) -> Vec<VcsKind> {
    VcsKind::ALL
        .into_iter()
        .filter(|kind| dir.join(kind.marker()).exists())
        .collect()
}

/// The version control in `root` and every folder above it, innermost first.
fn around(root: &Path) -> Vec<(VcsKind, PathBuf)> {
    root.ancestors()
        .flat_map(|dir| {
            kinds_in(dir)
                .into_iter()
                .map(|kind| (kind, dir.to_path_buf()))
        })
        .collect()
}

/// The user's other projects: the folders in `projects` other than `root`,
/// hidden ones left out, by name, at most [`MAX_OTHER_PROJECTS`].
fn others(root: &Path, projects: &Path) -> Vec<OtherProject> {
    let Ok(entries) = std::fs::read_dir(projects) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && !same(path, root))
        .filter(|path| !name_of(path).starts_with('.'))
        .collect();
    dirs.sort();
    dirs.truncate(MAX_OTHER_PROJECTS);
    dirs.iter()
        .map(|dir| OtherProject {
            name: name_of(dir),
            vcs: kinds_in(dir),
            tools: tools_of(dir),
        })
        .collect()
}

/// Whether `a` and `b` are the same folder.
fn same(a: &Path, b: &Path) -> bool {
    let canonical = |path: &Path| dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canonical(a) == canonical(b)
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// A project's tools: its PolyWright configuration's, then the words its
/// files give away that the configuration does not already say.
fn tools_of(dir: &Path) -> Vec<String> {
    let manifest = std::fs::read_to_string(dir.join(MARKER_DIR).join(MANIFEST_FILE)).ok();
    let mut tools: Vec<String> = manifest
        .and_then(|text| toml::from_str::<ProjectManifest>(&text).ok())
        .map(|manifest| manifest.tools)
        .unwrap_or_default();
    let mut listed = BTreeMap::new();
    for (file, word) in PROJECT_FILES {
        let known = tools.iter().any(|item| item.eq_ignore_ascii_case(word));
        if !known && has(dir, file, &mut listed) {
            tools.push(word.to_string());
        }
    }
    tools
}

/// Whether the project at `dir` has `file` (see [`PROJECT_FILES`]), with
/// each folder a pattern looks in `listed` once.
fn has<'a>(dir: &Path, file: &'a str, listed: &mut BTreeMap<&'a str, Vec<String>>) -> bool {
    let Some((folder, ext)) = file.split_once('*') else {
        return dir.join(file).is_file();
    };
    let names = listed.entry(folder).or_insert_with(|| {
        std::fs::read_dir(dir.join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
            .collect()
    });
    let ext = ext.to_lowercase();
    names
        .iter()
        .any(|name| name.len() > ext.len() && name.ends_with(&ext))
}

/// Whether git's global configuration under `home` names the user.
fn git_identity(home: &Path) -> bool {
    [home.join(".gitconfig"), home.join(".config/git/config")]
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .any(|text| names_a_user(&text))
}

/// Whether a git configuration file sets `user.name` or `user.email`.
pub fn names_a_user(config: &str) -> bool {
    let mut in_user = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_user = line
                .trim_start_matches('[')
                .trim_start()
                .starts_with("user");
            continue;
        }
        let key = line.split('=').next().unwrap_or_default().trim();
        if in_user && line.contains('=') && matches!(key, "name" | "email") {
            return true;
        }
    }
    false
}

/// The tools of [`TOOLS`] found in `path`'s folders (or a Windows `.exe`
/// or `.cmd`), else installed in one of `apps` ([`programs::find`]).
fn installed(path: &[PathBuf], apps: &[PathBuf]) -> Vec<&'static str> {
    TOOLS
        .into_iter()
        .filter(|tool| programs::find(tool, path, apps).is_some())
        .collect()
}

impl Evidence {
    /// The innermost version control around the project, if any.
    pub fn repository(&self) -> Option<&(VcsKind, PathBuf)> {
        self.here.first()
    }

    /// How many of the other projects use `kind`.
    pub fn others_using(&self, kind: VcsKind) -> usize {
        self.others
            .iter()
            .filter(|other| other.vcs.contains(&kind))
            .count()
    }

    /// Each tool the other projects use, with how many use it, most used
    /// first, then by name.
    pub fn tool_counts(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for word in self.others.iter().flat_map(|other| &other.tools) {
            *counts.entry(word.clone()).or_default() += 1;
        }
        let mut tools: Vec<(String, usize)> = counts.into_iter().collect();
        tools.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        tools
    }

    /// What was found about version control, one plain sentence per fact,
    /// for the user to see beside the question.
    pub fn version_control_lines(&self, projects: &Path) -> Vec<String> {
        let mut lines = vec![match self.repository() {
            Some((kind, dir)) => format!(
                "This folder is inside a {} repository ({}).",
                kind.name(),
                dir.display()
            ),
            None => "This folder isn’t in a repository, and neither are the folders around it."
                .to_string(),
        }];
        let total = self.others.len();
        let git = self.others_using(VcsKind::Git);
        lines.push(match (total, git) {
            (0, _) => format!("You have no other projects in {} yet.", projects.display()),
            (_, 0) => format!("None of your {total} other projects use git."),
            (total, git) if total == git => format!("All {total} of your other projects use git."),
            (total, git) => format!("{git} of your {total} other projects use git."),
        });
        for kind in [VcsKind::Jujutsu, VcsKind::Mercurial, VcsKind::Subversion] {
            let count = self.others_using(kind);
            if count > 0 {
                lines.push(format!("{count} of them use {}.", kind.name()));
            }
        }
        lines.push(
            match self.git_identity {
                true => "Git knows who you are: a global name or email is set.",
                false => "Git has no global name or email set.",
            }
            .to_string(),
        );
        lines.push(
            match self.tools.contains(&"git") {
                true => "git is installed.",
                false => "git isn’t installed.",
            }
            .to_string(),
        );
        lines
    }

    /// Everything that was found, for the Project Creator to read.
    pub fn report(&self, projects: &Path) -> String {
        let mut report = String::from("Version control:\n");
        for line in self.version_control_lines(projects) {
            report.push_str(&format!("- {line}\n"));
        }
        report.push_str(&format!(
            "\nThe user's other projects in {}: {}\n",
            projects.display(),
            self.others.len()
        ));
        for other in &self.others {
            let vcs: Vec<&str> = other.vcs.iter().map(|kind| kind.name()).collect();
            let vcs = if vcs.is_empty() {
                "no version control".to_string()
            } else {
                vcs.join(", ")
            };
            let tools = if other.tools.is_empty() {
                "tools unknown".to_string()
            } else {
                other.tools.join(", ")
            };
            report.push_str(&format!("- {}: {vcs}; {tools}\n", other.name));
        }
        let used: Vec<String> = self
            .tool_counts()
            .iter()
            .map(|(word, count)| format!("{word} ({count})"))
            .collect();
        if !used.is_empty() {
            report.push_str(&format!("Across them: {}\n", used.join(", ")));
        }
        let tools = if self.tools.is_empty() {
            "none of the common ones".to_string()
        } else {
            self.tools.join(", ")
        };
        report.push_str(&format!("\nInstalled tools: {tools}\n"));
        report
    }
}

#[cfg(test)]
mod tests;
