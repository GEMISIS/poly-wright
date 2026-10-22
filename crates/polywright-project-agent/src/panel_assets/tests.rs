//! A panel's assets: read from its folder or a proposal, held to the caps.

use super::*;

fn folder(dir: &Path) -> FolderAssets {
    FolderAssets {
        dir: dir.to_path_buf(),
    }
}

fn text(read: Result<Option<Arc<[u8]>>, PortError>) -> Option<String> {
    read.unwrap()
        .map(|bytes| String::from_utf8(bytes.to_vec()).unwrap())
}

#[test]
fn a_panel_folder_is_beside_its_file() {
    assert_eq!(
        panel_folder(Path::new("/p"), PanelStorage::Committed, "tests"),
        Path::new("/p/.polywright/panels/tests")
    );
    assert_eq!(
        panel_folder(Path::new("/p"), PanelStorage::Local, "tests"),
        Path::new("/p/.polywright/local/panels/tests")
    );
}

#[test]
fn a_folder_gives_its_allowed_files_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("transforms")).unwrap();
    std::fs::write(root.join("transforms/a.js"), "run").unwrap();
    std::fs::write(root.join("notes.exe"), "x").unwrap();
    let assets = folder(root);
    assert_eq!(
        text(assets.read("p", "transforms/a.js")),
        Some("run".to_string())
    );
    assert_eq!(text(assets.read("p", "transforms/b.js")), None);
    assert_eq!(text(assets.read("p", "../escape.js")), None);
    let refused = assets.read("p", "notes.exe").unwrap_err();
    assert_eq!(refused.kind, PortErrorKind::Denied);
    let folder_too = assets.read("p", "transforms").unwrap_err();
    assert_eq!(folder_too.kind, PortErrorKind::Denied);
}

#[cfg(unix)]
#[test]
fn a_folder_never_reads_through_a_link_and_reports_what_it_cannot_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("secret.txt"), "x").unwrap();
    std::os::unix::fs::symlink(root.join("secret.txt"), root.join("link.txt")).unwrap();
    let assets = folder(root);
    assert_eq!(
        assets.read("p", "link.txt").unwrap_err().kind,
        PortErrorKind::Denied
    );
    std::fs::write(root.join("locked.txt"), "x").unwrap();
    std::fs::set_permissions(
        root.join("locked.txt"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();
    let locked = assets.read("p", "locked.txt");
    std::fs::set_permissions(
        root.join("locked.txt"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    // Root can read anything; anyone else is refused by the OS.
    if let Err(error) = locked {
        assert_eq!(error.kind, PortErrorKind::Io);
    }
}
