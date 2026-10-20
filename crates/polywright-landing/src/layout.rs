//! Where a project's workspaces and landing history go.

use std::path::{Path, PathBuf};

/// The folder of workspaces under a project's landing folder.
pub(crate) const WORK: &str = "work";

/// The folder of pristine copies under a project's landing folder.
pub(crate) const BASE: &str = "base";

/// The folder of landing records under a project's landing folder.
pub(crate) const HISTORY: &str = "history";

/// The folder of file contents, by hash, under a project's landing folder.
pub(crate) const BLOBS: &str = "blobs";

/// The landing folder, under `landing`, of the project at `root`: its
/// folder name (in letters, digits, `-` and `_`, at most 40) and eight hex
/// digits of a hash of its full path, so two projects with one name stay
/// apart and the same project always finds its own.
pub fn project_dir(landing: &Path, root: &Path) -> PathBuf {
    let name: String = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                true => c,
                false => '-',
            },
        )
        .take(40)
        .collect();
    let name = match name.is_empty() {
        true => "project".to_string(),
        false => name,
    };
    let path = root.to_string_lossy();
    let hash = path.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    landing.join(format!("{name}-{hash:08x}"))
}

/// The folder every workspace of the project whose landing folder is `dir`
/// sits in: what Leviath's sidecar allows as its `--workdir-root`.
pub fn work_root(dir: &Path) -> PathBuf {
    dir.join(WORK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_s_folder_is_its_name_and_a_hash_of_its_path() {
        let landing = Path::new("/data/landing");
        let one = project_dir(landing, Path::new("/home/me/Projects/todo web"));
        let other = project_dir(landing, Path::new("/home/me/Other/todo web"));
        let name = one.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(one.parent(), Some(landing));
        assert_eq!(name.len(), "todo-web-".len() + 8);
        assert_eq!(name.get(..9), Some("todo-web-"));
        assert_ne!(one, other, "the same name in two places stays apart");
        assert_eq!(
            one,
            project_dir(landing, Path::new("/home/me/Projects/todo web"))
        );
        let root = project_dir(landing, Path::new("/"));
        let name = root.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name.get(..8), Some("project-"));
        let long = project_dir(landing, &Path::new("/p").join("x".repeat(80)));
        let name = long.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name.len(), 40 + 1 + 8);
    }

    #[test]
    fn workspaces_sit_under_work() {
        assert_eq!(
            work_root(Path::new("/data/landing/app-1")),
            PathBuf::from("/data/landing/app-1/work")
        );
    }
}
