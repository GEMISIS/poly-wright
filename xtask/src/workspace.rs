//! Reading the workspace: the root manifest's member list and each member's
//! manifest. Shared by `structure` and `version --check`.
//!
//! Members come from the root manifest rather than `cargo metadata`, so the
//! checks cost nothing and run the same offline. PolyWright lists its members
//! one by one; a glob member would fail to read, loudly, rather than being
//! skipped.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Path of the root manifest, relative to the workspace root.
pub const ROOT_MANIFEST: &str = "Cargo.toml";

/// One workspace member, as its manifest declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The member's directory, as the root manifest lists it (`crates/polywright-ui`).
    pub path: String,
    /// The `[package] name`.
    pub name: String,
    /// The full manifest text.
    pub manifest: String,
}

impl Member {
    /// Where this member's manifest lives, relative to the workspace root.
    pub fn manifest_path(&self) -> String {
        format!("{}/Cargo.toml", self.path)
    }
}

/// The workspace root this xtask was built from, so tests can run a command
/// against the real tree from any working directory.
pub fn workspace_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().unwrap_or(manifest_dir).to_path_buf()
}

/// Parse a manifest, naming it in the error.
pub fn parse_manifest(text: &str, path: &str) -> Result<toml::Table> {
    toml::from_str(text).with_context(|| format!("{path} is not valid TOML"))
}

/// The `[workspace] members` list of the root manifest, in order.
pub fn member_paths(root_manifest: &str) -> Result<Vec<String>> {
    let table = parse_manifest(root_manifest, ROOT_MANIFEST)?;
    let members = table
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(toml::Value::as_array)
        .with_context(|| format!("{ROOT_MANIFEST} has no `[workspace] members` list"))?;
    Ok(members
        .iter()
        .filter_map(toml::Value::as_str)
        .map(str::to_owned)
        .collect())
}

/// Build a [`Member`] from its directory and manifest text.
pub fn member(path: &str, manifest: String) -> Result<Member> {
    let manifest_path = format!("{path}/Cargo.toml");
    let table = parse_manifest(&manifest, &manifest_path)?;
    let name = table
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(toml::Value::as_str)
        .with_context(|| format!("{manifest_path} has no `[package] name`"))?
        .to_owned();
    Ok(Member {
        path: path.to_owned(),
        name,
        manifest,
    })
}

/// Read the root manifest and every member's manifest under `root`.
///
/// Returns the root manifest's text alongside the members, since every caller
/// needs both.
pub fn read_members(root: &Path) -> Result<(String, Vec<Member>)> {
    let root_manifest = read(root, ROOT_MANIFEST)?;
    let mut members = Vec::new();
    for path in member_paths(&root_manifest)? {
        let manifest = read(root, &format!("{path}/Cargo.toml"))?;
        members.push(member(&path, manifest)?);
    }
    Ok((root_manifest, members))
}

/// Read a workspace-relative file, naming it in the error.
pub fn read(root: &Path, relative: &str) -> Result<String> {
    std::fs::read_to_string(root.join(relative))
        .with_context(|| format!("reading {relative}: run `cargo xtask` from the workspace root"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "[workspace]\nmembers = [\n    \"crates/a\",\n    \"xtask\",\n]\n";

    /// Write `files` under a fresh temp directory.
    fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, body) in files {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, body).unwrap();
        }
        dir
    }

    #[test]
    fn the_workspace_root_holds_the_root_manifest() {
        let root = workspace_root();
        assert!(root.join(ROOT_MANIFEST).is_file(), "{}", root.display());
        assert!(root.join("xtask").is_dir(), "{}", root.display());
    }

    #[test]
    fn member_paths_reads_the_list_in_order() {
        assert_eq!(member_paths(ROOT).unwrap(), vec!["crates/a", "xtask"]);
    }

    #[test]
    fn member_paths_rejects_bad_toml_and_a_missing_list() {
        let bad = member_paths("[workspace\n").unwrap_err();
        assert!(bad.to_string().contains("not valid TOML"), "{bad}");
        let none = member_paths("[package]\nname = \"x\"\n").unwrap_err();
        assert!(
            none.to_string().contains("no `[workspace] members`"),
            "{none}"
        );
    }

    #[test]
    fn member_reads_the_package_name() {
        let m = member("crates/a", "[package]\nname = \"a\"\n".to_owned()).unwrap();
        assert_eq!(m.name, "a");
        assert_eq!(m.manifest_path(), "crates/a/Cargo.toml");
        let err = member("crates/b", "[lints]\nworkspace = true\n".to_owned()).unwrap_err();
        assert!(
            err.to_string()
                .contains("crates/b/Cargo.toml has no `[package] name`"),
            "{err}"
        );
    }

    #[test]
    fn read_members_reads_every_listed_manifest() {
        let dir = tree(&[
            (ROOT_MANIFEST, ROOT),
            ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("xtask/Cargo.toml", "[package]\nname = \"xtask\"\n"),
        ]);
        let (root, members) = read_members(dir.path()).unwrap();
        assert_eq!(root, ROOT);
        let names: Vec<&str> = members.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, vec!["a", "xtask"]);
    }

    #[test]
    fn read_members_fails_on_any_missing_or_malformed_manifest() {
        let missing_root = tree(&[]);
        let err = read_members(missing_root.path()).unwrap_err();
        assert!(err.to_string().contains("reading Cargo.toml"), "{err}");

        let bad_list = tree(&[(ROOT_MANIFEST, "[workspace]\n")]);
        assert!(read_members(bad_list.path()).is_err());

        let missing_member = tree(&[(ROOT_MANIFEST, ROOT)]);
        let err = read_members(missing_member.path()).unwrap_err();
        assert!(err.to_string().contains("crates/a/Cargo.toml"), "{err}");

        let nameless = tree(&[
            (ROOT_MANIFEST, ROOT),
            ("crates/a/Cargo.toml", "[package]\n"),
        ]);
        assert!(read_members(nameless.path()).is_err());
    }

    #[test]
    fn the_real_workspace_reads_cleanly() {
        let (_, members) = read_members(&workspace_root()).unwrap();
        let names: Vec<&str> = members.iter().map(|m| m.name.as_str()).collect();
        assert!(names.contains(&"xtask"), "{names:?}");
        assert!(names.contains(&"polywright-ui"), "{names:?}");
    }
}
