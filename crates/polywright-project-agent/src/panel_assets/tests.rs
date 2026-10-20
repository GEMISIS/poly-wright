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

#[test]
fn a_proposal_reads_its_own_assets_first() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.js"), "on disk").unwrap();
    std::fs::write(dir.path().join("b.js"), "kept").unwrap();
    let proposed = ProposedAssets {
        assets: BTreeMap::from([("a.js".to_string(), "proposed".to_string())]),
        folder: folder(dir.path()),
    };
    assert_eq!(
        text(proposed.read("p", "a.js")),
        Some("proposed".to_string())
    );
    assert_eq!(text(proposed.read("p", "b.js")), Some("kept".to_string()));
    assert_eq!(text(proposed.read("p", "c.js")), None);
}

#[test]
fn a_proposals_assets_are_held_to_their_types_and_caps() {
    let one =
        |path: &str, text: String| assets_problem(&BTreeMap::from([(path.to_string(), text)]));
    assert_eq!(one("transforms/a.js", "x".to_string()), None);
    assert_eq!(one("web/index.html", "x".to_string()), None);
    assert!(
        one("../a.js", "x".to_string())
            .unwrap()
            .contains("not allowed")
    );
    let wasm = one("transforms/a.wasm", "x".to_string()).unwrap();
    assert!(wasm.contains(".js, .mjs"), "{wasm}");
    assert!(
        one("README", "x".to_string())
            .unwrap()
            .contains("must be one of")
    );
    let big = one("a.js", "x".repeat(PANEL_ASSET_CAP + 1)).unwrap();
    assert!(big.contains("each may have at most"), "{big}");
    let many: BTreeMap<String, String> = (0..5)
        .map(|i| (format!("t{i}.js"), "x".repeat(PANEL_ASSET_CAP)))
        .collect();
    let total = assets_problem(&many).unwrap();
    assert!(total.contains("together"), "{total}");
}

#[test]
fn assets_are_written_into_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let assets = BTreeMap::from([
        ("transforms/a.js".to_string(), "run".to_string()),
        ("notes.md".to_string(), "# Notes".to_string()),
    ]);
    write_assets(dir.path(), &assets).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("transforms/a.js")).unwrap(),
        "run"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("notes.md")).unwrap(),
        "# Notes"
    );
    // A file where the folder should be stops it.
    let blocked = tempfile::tempdir().unwrap();
    std::fs::write(blocked.path().join("transforms"), "").unwrap();
    assert!(write_assets(blocked.path(), &assets).is_err());
    // So does a folder where the file should be.
    let taken = tempfile::tempdir().unwrap();
    std::fs::create_dir(taken.path().join("notes.md")).unwrap();
    assert!(write_assets(taken.path(), &assets).is_err());
}
