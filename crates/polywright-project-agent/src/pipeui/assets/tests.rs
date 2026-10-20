use polywright_testkit::TempProject;

use super::*;

#[test]
fn a_panel_reads_assets_from_its_own_folder_where_its_file_is_kept() {
    let temp = TempProject::named("t")
        .with_file(".polywright/panels/tests/transforms/a.js", "committed")
        .with_file(".polywright/local/panels/mine/transforms/a.js", "local");
    let assets = PanelAssets::new(temp.path());
    let read = |panel: &str, path: &str| assets.read(panel, path).unwrap();
    assert_eq!(&*read("tests", "transforms/a.js").unwrap(), b"committed");
    assert_eq!(
        read("mine", "transforms/a.js"),
        None,
        "committed when unknown"
    );
    assets.set(BTreeMap::from([("mine".to_owned(), PanelStorage::Local)]));
    assert_eq!(&*read("mine", "transforms/a.js").unwrap(), b"local");
    assert_eq!(assets.folder("mine"), ".polywright/local/panels/mine");
    assert_eq!(read("tests", "transforms/none.js"), None);
}

#[test]
fn an_asset_stays_inside_its_panel_and_the_project() {
    let temp = TempProject::named("t").with_file(".polywright/panels/p/x/a.js", "");
    let assets = PanelAssets::new(temp.path());
    let bad_panel = assets.read("Bad", "a.js").unwrap_err();
    assert_eq!(bad_panel.kind, PortErrorKind::Invalid);
    let bad_path = assets.read("p", "../q/a.js").unwrap_err();
    assert_eq!(bad_path.kind, PortErrorKind::Invalid);
    let folder = assets.read("p", "x").unwrap_err();
    assert_eq!(folder.kind, PortErrorKind::Io);
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("a.js"), "x").unwrap();
        let link = temp.path().join(".polywright/panels/p/out");
        std::os::unix::fs::symlink(outside.path(), link).unwrap();
        let escaped = assets.read("p", "out/a.js").unwrap_err();
        assert_eq!(escaped.kind, PortErrorKind::Denied);
    }
}
