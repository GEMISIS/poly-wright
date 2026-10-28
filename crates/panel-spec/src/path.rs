//! Project paths: which files a panel may name, and globs over them.
//!
//! A project path is relative, `/`-separated, with no `.` or
//! `..` parts, no drive, no `.git` part at any depth, and not inside
//! `.polywright/worktrees/`. A host checks every path again against its
//! real filesystem (containment, symlinks); these rules are the part that
//! needs no filesystem.

use std::fmt;

use serde::{Deserialize, Serialize};

/// What a project file's path must look like, for messages.
pub const RULE: &str = "name a file relative to the project root, with \"/\" between its \
     parts and no \".\" or \"..\" parts, with no .git part and outside .polywright/worktrees/, \
     such as \"docs/architecture.md\"";

/// The longest a panel or node id may be.
pub const MAX_ID_LEN: usize = 64;

/// A path that passed [`check`]: safe to hand to a host's file system.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectPath(String);

impl ProjectPath {
    /// `path`, when it follows the rules; the message says why not.
    pub fn new(path: &str) -> Result<Self, String> {
        match project_path_error(path) {
            Some(why) => Err(why),
            None => Ok(Self(path.to_owned())),
        }
    }

    /// The path as written.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The last part: `a.md` in `docs/a.md`.
    pub fn file_name(&self) -> &str {
        self.0
            .rsplit_once('/')
            .map_or(self.0.as_str(), |(_, name)| name)
    }

    /// The folder it is in, `None` at the project root.
    pub fn parent(&self) -> Option<&str> {
        self.0.rsplit_once('/').map(|(dir, _)| dir)
    }
}

impl fmt::Display for ProjectPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for ProjectPath {
    type Error = String;

    fn try_from(path: String) -> Result<Self, Self::Error> {
        Self::new(&path)
    }
}

impl From<ProjectPath> for String {
    fn from(path: ProjectPath) -> Self {
        path.0
    }
}

/// Checks that `path` names a file inside the project that a panel may
/// name: relative, `/`-separated, with no `.` or `..` parts, no drive, no
/// `.git` part at any depth, and not inside `.polywright/worktrees/` (in
/// any letter case, since macOS and Windows ignore it). Says what is wrong
/// otherwise.
pub fn check(path: &str) -> Result<(), &'static str> {
    if path.is_empty() {
        return Err("it is empty");
    }
    if path.starts_with('/') {
        return Err("it starts with \"/\"");
    }
    if path.contains('\\') {
        return Err("it uses \"\\\" between its parts");
    }
    if path.chars().any(char::is_control) {
        return Err("it has a control character");
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts[0].contains(':') {
        return Err("it names a drive or a URL");
    }
    if parts.iter().any(|part| part.is_empty()) {
        return Err("it has an empty part");
    }
    if parts.iter().any(|part| matches!(*part, "." | "..")) {
        return Err("it has a \".\" or \"..\" part");
    }
    if parts.iter().any(|part| part.eq_ignore_ascii_case(".git")) {
        return Err("it points into .git/");
    }
    let lower = |index: usize| parts.get(index).map(|part| part.to_ascii_lowercase());
    if lower(0).as_deref() == Some(".polywright") && lower(1).as_deref() == Some("worktrees") {
        return Err("it points into .polywright/worktrees/, where tasks keep their own copies");
    }
    Ok(())
}

/// Why `path` can't name a project file, or `None` when it can.
pub fn project_path_error(path: &str) -> Option<String> {
    check(path)
        .err()
        .map(|why| format!("{path:?} can't be used: {why}; {RULE}"))
}

/// Whether `id` can name a panel: 1-64 lowercase ASCII letters, digits and
/// dashes.
pub fn is_panel_id(id: &str) -> bool {
    (1..=MAX_ID_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `id` can name a node (an element with an `id`, a source,
/// transform, command or sink) or a port: 1-64 lowercase ASCII letters,
/// digits, dashes and underscores, starting with a letter. No dots, so
/// `node.port` splits unambiguously.
pub fn is_node_id(id: &str) -> bool {
    (1..=MAX_ID_LEN).contains(&id.len())
        && id.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Whether `glob` matches `path`, part by part: `*` is any run of
/// characters within a part, `?` one character, and a `**` part any number
/// of parts. Without wildcards it is an exact match.
pub fn glob_matches(glob: &str, path: &str) -> bool {
    let globs: Vec<&str> = glob.split('/').collect();
    let parts: Vec<&str> = path.split('/').collect();
    parts_match(&globs, &parts)
}

/// Whether the glob parts `globs` match the path parts `parts`: a `**`
/// part takes any number of path parts, every other part exactly one.
///
/// Greedy with one backtrack point (the last `**` seen), so it is
/// O(globs × parts) however many `**` an agent writes, never exponential.
fn parts_match(globs: &[&str], parts: &[&str]) -> bool {
    wildcard_match(
        globs,
        parts,
        |glob| *glob == "**",
        |glob, part| part_matches(glob.as_bytes(), part.as_bytes()),
    )
}

/// Whether one glob part matches one path part: `*` is any run of bytes,
/// `?` one byte. Linear backtracking, as [`parts_match`].
fn part_matches(glob: &[u8], part: &[u8]) -> bool {
    wildcard_match(
        glob,
        part,
        |byte| *byte == b'*',
        |byte, other| *byte == b'?' || byte == other,
    )
}

/// The classic linear wildcard match: `star` tells the tokens that take
/// any run of elements, `one` whether a token takes one element.
fn wildcard_match<G, P>(
    globs: &[G],
    items: &[P],
    star: impl Fn(&G) -> bool,
    one: impl Fn(&G, &P) -> bool,
) -> bool {
    let (mut g, mut i) = (0, 0);
    // The token after the last star, and the item it was tried from.
    let mut back: Option<(usize, usize)> = None;
    while i < items.len() {
        match globs.get(g) {
            Some(token) if star(token) => {
                g += 1;
                back = Some((g, i));
            }
            Some(token) if one(token, &items[i]) => {
                g += 1;
                i += 1;
            }
            _ => match back {
                Some((after, from)) => {
                    g = after;
                    i = from + 1;
                    back = Some((after, from + 1));
                }
                None => return false,
            },
        }
    }
    globs[g..].iter().all(star)
}

/// Whether `path` is a project path that one of the declared `files`
/// entries (paths or globs) names or matches.
pub fn declares(files: &[String], path: &str) -> bool {
    project_path_error(path).is_none() && files.iter().any(|entry| glob_matches(entry, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_paths_follow_the_file_binding_rules() {
        for allowed in [
            "docs/architecture.md",
            ".polywright/panels/roadmap.json",
            ".gitignore",
            "docs/a:b.md",
            "src/.git-hooks/x",
            "README",
        ] {
            assert_eq!(check(allowed), Ok(()), "{allowed}");
        }
        let cases = [
            ("", "it is empty"),
            ("/etc/passwd", r#"it starts with "/""#),
            (r"docs\a.md", r#"it uses "\" between its parts"#),
            ("docs/a\u{7}.md", "it has a control character"),
            ("C:/x.md", "it names a drive or a URL"),
            ("https://example.com/a.md", "it names a drive or a URL"),
            ("docs//a.md", "it has an empty part"),
            ("docs/", "it has an empty part"),
            ("./docs/a.md", r#"it has a "." or ".." part"#),
            ("docs/../../a.md", r#"it has a "." or ".." part"#),
            (".git/config", "it points into .git/"),
            (".GIT/HEAD", "it points into .git/"),
            ("vendor/lib/.git/config", "it points into .git/"),
            ("docs/.Git/hooks/pre-commit", "it points into .git/"),
            (
                ".polywright/worktrees/task_1/docs/a.md",
                "it points into .polywright/worktrees/, where tasks keep their own copies",
            ),
            (
                ".Polywright/WorkTrees/x",
                "it points into .polywright/worktrees/, where tasks keep their own copies",
            ),
        ];
        for (path, why) in cases {
            assert_eq!(check(path), Err(why), "{path}");
            assert_eq!(
                project_path_error(path),
                Some(format!("{path:?} can't be used: {why}; {RULE}"))
            );
        }
        assert_eq!(project_path_error("docs/a.md"), None);
    }

    #[test]
    fn project_path_values() {
        let path = ProjectPath::new("docs/a.md").unwrap();
        assert_eq!(path.as_str(), "docs/a.md");
        assert_eq!(path.file_name(), "a.md");
        assert_eq!(path.parent(), Some("docs"));
        assert_eq!(path.to_string(), "docs/a.md");
        let root = ProjectPath::new("README").unwrap();
        assert_eq!((root.file_name(), root.parent()), ("README", None));
        assert!(
            ProjectPath::new("../x")
                .unwrap_err()
                .contains("can't be used")
        );
        let json = serde_json::to_string(&path).unwrap();
        assert_eq!(json, r#""docs/a.md""#);
        assert_eq!(serde_json::from_str::<ProjectPath>(&json).unwrap(), path);
        assert!(serde_json::from_str::<ProjectPath>(r#""/x""#).is_err());
    }

    #[test]
    fn ids() {
        assert!(is_panel_id("model-viewer") && !is_panel_id("") && !is_panel_id("A"));
        assert!(!is_panel_id(&"a".repeat(65)) && is_panel_id(&"a".repeat(64)));
        assert!(!is_panel_id("a_b"));
        for good in ["run", "save-history", "a_1", "x"] {
            assert!(is_node_id(good), "{good}");
        }
        for bad in ["", "1a", "-a", "a.b", "A", "a b", &"a".repeat(65)] {
            assert!(!is_node_id(bad), "{bad}");
        }
    }

    #[test]
    fn globs_match_part_by_part() {
        for (glob, path) in [
            ("models/robot.glb", "models/robot.glb"),
            ("models/*.glb", "models/robot.glb"),
            ("models/**/*.glb", "models/robot.glb"),
            ("models/**/*.glb", "models/arm/v2/arm.glb"),
            ("**", "a/b/c"),
            ("models/r?bot.*", "models/robot.gltf"),
            ("data/*", "data/x"),
            ("**/**/x", "x"),
            ("a/**/**/b", "a/b"),
            ("a*b*c", "abxbc"),
            ("*", ""),
        ] {
            assert!(glob_matches(glob, path), "{glob} {path}");
        }
        for (glob, path) in [
            ("models/*.glb", "models/arm/robot.glb"),
            ("models/*.glb", "models/robot.gltf"),
            ("models/r?bot.glb", "models/rbot.glb"),
            ("models/robot.glb", "models/robot.glb/x"),
            ("models/**", "docs/a.md"),
            ("a/b", "a"),
            ("a/**/b", "a/c"),
            ("*x", "abc"),
        ] {
            assert!(!glob_matches(glob, path), "{glob} {path}");
        }
    }

    #[test]
    fn a_declared_entry_names_the_files_a_panel_may_reach() {
        let files = [
            "models/**/*.glb".to_owned(),
            "docs/parts.md".to_owned(),
            "**".to_owned(),
        ];
        assert!(declares(&files[..2], "models/robot.glb"));
        assert!(declares(&files[..2], "docs/parts.md"));
        assert!(!declares(&files[..2], "docs/other.md"));
        assert!(declares(&files, "src/main.rs"));
        assert!(
            !declares(&files, ".git/config"),
            "never .git, whatever matches"
        );
        assert!(!declares(&files, "models/../.git/x.glb"));
    }

    #[test]
    fn hostile_globs_match_in_linear_time() {
        let deep = vec!["a"; 200].join("/");
        let stars = format!("{}/zzz", vec!["**"; 40].join("/"));
        assert!(!glob_matches(&stars, &deep));
        let name = "a".repeat(5000);
        assert!(!glob_matches("*a*a*a*a*a*a*a*a*a*a*a*a*b", &name));
        assert!(glob_matches("*a*a*a*a*a*a*a*a*a*a*a*a*", &name));
    }
}
