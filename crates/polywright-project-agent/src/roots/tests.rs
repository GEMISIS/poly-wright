//! A project's root prefix: its setting, else what its code shows, else
//! asked; never one PolyWright assumes.

use polywright_core::manifest::ProjectManifest;
use polywright_core::store::StateStore;

use super::*;

/// One code file's text, as [`detect`] reads them.
fn code(text: &str) -> Vec<(String, String)> {
    vec![("src/main.src".to_owned(), text.to_owned())]
}

/// A project folder with the file `art/hero.png`.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("art")).unwrap();
    std::fs::write(dir.path().join("art/hero.png"), "png").unwrap();
    dir
}

#[test]
fn the_prefix_is_the_one_the_codes_paths_resolve_with() {
    let dir = project();
    let root = dir.path();
    // A scheme, a web root, a URL and a path that names nothing there.
    let found = detect(
        root,
        &code(
            "load(\"asset://art/hero.png\") + load('asset://art/hero.png')\n\
             img = \"/art/hero.png\"\nurl = \"https://x.org/art/hero.png\"\n\
             gone = \"asset://art/gone.png\"\nnet = \"//cdn/art/hero.png\"\n\
             bad = \"9x://art/hero.png\" + \"a b://art/hero.png\" + \"asset://\"",
        ),
    );
    assert_eq!(
        found,
        BTreeMap::from([("/".to_owned(), 1), ("asset://".to_owned(), 1)])
    );
    assert_eq!(split("asset://art/a.png"), Some(("asset://", "art/a.png")));
    assert_eq!(split("/art/a.png"), Some(("/", "art/a.png")));
    assert_eq!(split("art/a.png"), None);
}

#[test]
fn the_setting_wins_then_the_one_way_the_code_shows_then_the_user_is_asked() {
    let dir = project();
    let root = dir.path();
    let one = code("load(\"asset://art/hero.png\")");
    let mut manifest = ProjectManifest::named("p");
    manifest.root_prefix = Some("game:".to_owned());
    assert_eq!(roots(Some(&manifest), root, &one), Roots::of("game:"));
    assert_eq!(roots(None, root, &one), Roots::of("asset://"));
    assert_eq!(roots(None, root, &one).ask(), None);
    let none = roots(None, root, &code("load(\"art/hero.png\")"));
    assert_eq!(none, Roots::default());
    assert_eq!(none.strip("asset://art/hero.png"), None);
    assert_eq!(none.ask(), None);
    let two = roots(
        None,
        root,
        &code("a = \"asset://art/hero.png\"\nb = \"/art/hero.png\""),
    );
    assert_eq!(two.prefix, None);
    assert_eq!(
        two.ask().unwrap(),
        "The project's code names its files from the root as \"/\" and \"asset://\": say \
         which its root is (root_prefix in .polywright/project.toml), so the files it names \
         are checked."
    );
    assert_eq!(Roots::of("asset://").strip("asset://a.png"), Some("a.png"));
}

#[test]
fn a_prefix_the_code_shows_is_kept_as_the_projects_setting() {
    let rig = crate::tests::support::Rig::new(Vec::new());
    let root = rig.project.root.clone();
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/hero.png"), "png").unwrap();
    let texts = code("load(\"asset://art/hero.png\")");
    let store = rig.store.clone();
    let unit = rig.unit();
    // Code that shows none sets none.
    assert_eq!(unit.service.roots(&code("x")), Roots::default());
    assert_eq!(
        store.inner.load_manifest().unwrap().unwrap().root_prefix,
        None
    );
    // A setting that can't be saved is found again the next time.
    store.fail.set("save_manifest");
    assert_eq!(unit.service.roots(&texts), Roots::of("asset://"));
    assert_eq!(
        store.inner.load_manifest().unwrap().unwrap().root_prefix,
        None
    );
    store.fail.clear("save_manifest");
    assert_eq!(unit.service.roots(&texts), Roots::of("asset://"));
    let saved = store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(saved.root_prefix.as_deref(), Some("asset://"));
    // Once set, the setting is the project's, whatever the code shows.
    let other = code("load(\"/art/hero.png\")");
    assert_eq!(unit.service.roots(&other), Roots::of("asset://"));
}

#[test]
fn a_path_inside_a_vendored_addon_is_no_evidence_for_the_root_prefix() {
    let dir = project();
    for (path, text) in [
        ("addons/gut/plugin.cfg", "[plugin]"),
        ("addons/gut/test.gd", "load(\"res://art/hero.png\")"),
        ("src/main.src", "load(\"asset://art/hero.png\")"),
    ] {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let texts = crate::tuning::code_texts(dir.path());
    let found = roots(None, dir.path(), &texts);
    assert_eq!(found.prefix.as_deref(), Some("asset://"));
}
