use std::sync::mpsc;

use pipeui_core::recipes;
use polywright_testkit::TempProject;

use super::*;

/// A recipe's document compiled against PolyWright's catalog.
pub(crate) fn compiled(recipe: &str) -> Compiled {
    let recipe = recipes::get(recipe).unwrap();
    let catalog = polywright_core::pipe_catalog::catalog();
    pipeui_core::compile(&recipe.document(), &catalog, &recipe.reader()).unwrap()
}

fn path(text: &str) -> ProjectPath {
    ProjectPath::new(text).unwrap()
}

fn fence(reads: &[&str], writes: &[&str]) -> Arc<Fence> {
    let fence = Arc::new(Fence::default());
    fence.set(Declared {
        reads: reads.iter().map(|s| (*s).to_owned()).collect(),
        writes: writes.iter().map(|s| (*s).to_owned()).collect(),
    });
    fence
}

#[test]
fn polywright_keeps_its_own_folder() {
    assert!(host_owned(".polywright/panels/a.json"));
    assert!(host_owned(".PolyWright/x"));
    assert!(!host_owned("src/.polywright"));
    assert!(!host_owned("README.md"));
}

#[test]
fn panels_declare_their_sources_and_their_live_sinks() {
    let mut preview = Declared::default();
    preview.add(&compiled("config-editor"), false);
    assert_eq!(
        preview.reads,
        ["config/settings.json", "config/settings.json"]
    );
    assert!(preview.writes.is_empty(), "a preview never writes");
    let mut live = Declared::default();
    live.add(&compiled("config-editor"), true);
    assert_eq!(live.writes, ["config/settings.json"]);
    let mut docs = Declared::default();
    docs.add(&compiled("docs-viewer"), true);
    assert!(docs.reads.contains(&"docs/**/*.md".to_owned()), "{docs:?}");
    assert!(docs.reads.contains(&"README.md".to_owned()));
}

#[test]
fn the_fence_admits_only_what_running_panels_declare() {
    let fence = fence(&["docs/**", ".polywright/x.json"], &["out.json"]);
    assert!(fence.may_read("docs/a.md"));
    assert!(!fence.may_read("src/a.rs"));
    assert!(!fence.may_read(".polywright/x.json"), "never PolyWright's");
    assert!(fence.may_write("out.json"));
    assert!(!fence.may_write("docs/a.md"));
    fence.set(Declared {
        reads: Vec::new(),
        writes: vec![".polywright/y.json".to_owned()],
    });
    assert!(!fence.may_read("docs/a.md"));
    assert!(!fence.may_write(".polywright/y.json"));
}

#[test]
fn io_errors_become_port_errors_of_their_kind() {
    let kind = |kind| port_error(&io::Error::new(kind, "x")).kind;
    assert_eq!(kind(io::ErrorKind::NotFound), PortErrorKind::NotFound);
    assert_eq!(kind(io::ErrorKind::PermissionDenied), PortErrorKind::Denied);
    assert_eq!(kind(io::ErrorKind::Other), PortErrorKind::Io);
}

#[test]
fn a_write_target_follows_links_and_stays_inside() {
    let temp = TempProject::named("t").with_file("docs/a.md", "a");
    let root = temp.path();
    let real = dunce::canonicalize(root).unwrap();
    assert_eq!(target(root, "docs/a.md").unwrap(), real.join("docs/a.md"));
    assert_eq!(
        target(root, "docs/new/b.md").unwrap(),
        real.join("docs/new/b.md")
    );
    assert_eq!(target(root, "fresh/c.md").unwrap(), real.join("fresh/c.md"));
    assert_eq!(target(root, "top.md").unwrap(), real.join("top.md"));
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("out")).unwrap();
        let why = target(root, "out/x.md").unwrap_err();
        assert!(why.contains("outside the project"), "{why}");
        std::os::unix::fs::symlink(root.join("gone"), root.join("dangling")).unwrap();
        assert!(target(root, "dangling").is_err());
    }
    let missing = root.join("no-such-project");
    assert!(
        target(&missing, "a.md")
            .unwrap_err()
            .contains("can't be read")
    );
}

#[test]
fn a_listing_skips_version_control_dependencies_and_polywright() {
    let temp = TempProject::named("t")
        .with_file("src/a.rs", "a")
        .with_file("src/b.txt", "bb")
        .with_file("node_modules/x/index.js", "")
        .with_file(".polywright/panels/p.json", "{}")
        .with_file(".git/config", "");
    let all = matching(temp.path(), &["**".to_owned()]);
    let paths: Vec<&str> = all.iter().map(|file| file.path.as_str()).collect();
    assert!(paths.contains(&"src/a.rs"), "{paths:?}");
    assert!(paths.iter().all(|path| !path.starts_with("node_modules")));
    assert!(paths.iter().all(|path| !path.starts_with(".polywright")));
    assert!(paths.iter().all(|path| !path.starts_with(".git/")));
    let txt = matching(temp.path(), &["src/*.txt".to_owned()]);
    assert_eq!(txt.len(), 1);
    assert_eq!(txt[0].size, Some(2));
    assert_eq!(txt[0].mime.as_deref(), Some("text/plain"));
    assert!(txt[0].modified_ms.is_some());
    let mut none = Vec::new();
    walk(&temp.path().join("missing"), "", &mut none);
    assert!(none.is_empty());
}

#[test]
fn panels_read_only_declared_files() {
    let temp = TempProject::named("t")
        .with_file("docs/a.md", "hello")
        .with_file("src/secret.rs", "x");
    std::fs::create_dir_all(temp.path().join("docs/dir")).unwrap();
    let fs = PolyFs::new(temp.path(), fence(&["docs/**", ".polywright/**"], &[]));
    assert_eq!(&*fs.read(&path("docs/a.md")).unwrap().unwrap(), b"hello");
    assert_eq!(fs.read(&path("docs/none.md")).unwrap(), None);
    let denied = fs.read(&path("src/secret.rs")).unwrap_err();
    assert_eq!(denied.kind, PortErrorKind::Denied);
    assert!(
        denied
            .message
            .contains("no running panel declares src/secret.rs")
    );
    let own = fs.read(&path(".polywright/state.json")).unwrap_err();
    assert!(own.message.contains("belongs to PolyWright"), "{own}");
    let folder = fs.read(&path("docs/dir")).unwrap_err();
    assert_eq!(folder.kind, PortErrorKind::Io);
    let listed = fs.list(&["**".to_owned()]).unwrap();
    let paths: Vec<&str> = listed.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["docs/a.md"]);
}

#[test]
fn panels_write_only_declared_files_against_their_base() {
    let temp = TempProject::named("t").with_file("out.json", "old");
    let fs = PolyFs::new(temp.path(), fence(&[], &["out.json", "new/*.json", "dir"]));
    let old = ContentHash::of(b"old");
    let hash = fs
        .write(&path("out.json"), b"one", Base::Hash(old))
        .unwrap();
    assert_eq!(hash, ContentHash::of(b"one"));
    assert_eq!(
        std::fs::read_to_string(temp.path().join("out.json")).unwrap(),
        "one"
    );
    let conflict = fs
        .write(&path("out.json"), b"two", Base::Hash(old))
        .unwrap_err();
    assert_eq!(
        conflict,
        WriteError::Conflict {
            current: Some(ContentHash::of(b"one"))
        }
    );
    let exists = fs
        .write(&path("out.json"), b"two", Base::Absent)
        .unwrap_err();
    assert!(matches!(exists, WriteError::Conflict { .. }));
    fs.write(&path("out.json"), b"any", Base::Any).unwrap();
    fs.write(&path("new/a.json"), b"{}", Base::Absent).unwrap();
    assert!(temp.path().join("new/a.json").exists());
    let denied = fs.write(&path("other.json"), b"x", Base::Any).unwrap_err();
    assert!(matches!(denied, WriteError::Port(e) if e.kind == PortErrorKind::Denied));
    std::fs::create_dir_all(temp.path().join("dir")).unwrap();
    let folder = fs.write(&path("dir"), b"x", Base::Any).unwrap_err();
    assert!(matches!(folder, WriteError::Port(_)), "{folder:?}");
}

#[test]
fn binary_files_are_written_whole_when_they_are_what_their_name_says() {
    let temp = TempProject::named("t");
    let fs = PolyFs::new(temp.path(), fence(&[], &["art/*.png", "art/*.bin"]));
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\xff\0\x01";
    let hash = fs.write(&path("art/sheet.png"), png, Base::Absent).unwrap();
    assert_eq!(hash, ContentHash::of(png));
    assert_eq!(
        std::fs::read(temp.path().join("art/sheet.png")).unwrap(),
        png
    );
    let refused = |name: &str, data: &[u8]| match fs.write(&path(name), data, Base::Any) {
        Err(WriteError::Port(error)) if error.kind == PortErrorKind::Denied => error.message,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        refused("art/sheet.png", b"{}"),
        "art/sheet.png: the bytes aren't image/png data"
    );
    assert_eq!(
        refused("art/big.bin", &vec![0; MAX_WRITE + 1]),
        format!("art/big.bin: a panel writes at most {MAX_WRITE} bytes to a file")
    );
    assert_eq!(
        std::fs::read(temp.path().join("art/sheet.png")).unwrap(),
        png
    );
    assert!(!temp.path().join("art/big.bin").exists());
}

#[cfg(unix)]
#[test]
fn a_write_that_leaves_the_project_or_fails_says_why() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempProject::named("t");
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), temp.path().join("out")).unwrap();
    std::fs::create_dir_all(temp.path().join("locked")).unwrap();
    let fs = PolyFs::new(temp.path(), fence(&[], &["out/a.json", "locked/a.json"]));
    let outside = fs.write(&path("out/a.json"), b"x", Base::Any).unwrap_err();
    assert!(matches!(outside, WriteError::Port(e) if e.kind == PortErrorKind::Denied));
    let locked = temp.path().join("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let failed = fs
        .write(&path("locked/a.json"), b"x", Base::Any)
        .unwrap_err();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(failed, WriteError::Port(_)), "{failed:?}");
}

#[cfg(unix)]
#[test]
fn a_link_never_leads_a_panel_into_polywright_s_folder() {
    let temp = TempProject::named("t")
        .with_file(".polywright/local/pipeui/approvals.json", "{}")
        .with_file("docs/a.md", "a");
    let root = temp.path();
    std::os::unix::fs::symlink(root.join(".polywright/local/pipeui"), root.join("docs/p")).unwrap();
    std::os::unix::fs::symlink(root.join(".POLYWRIGHT"), root.join("upper")).unwrap();
    let why = target(root, "docs/p/approvals.json").unwrap_err();
    assert!(why.contains("belongs to PolyWright"), "{why}");
    assert!(target(root, "upper/new.json").is_err());
    let fs = PolyFs::new(
        root,
        fence(&["docs/**"], &["docs/p/approvals.json", "docs/p/new.json"]),
    );
    let read = fs.read(&path("docs/p/approvals.json")).unwrap_err();
    assert_eq!(read.kind, PortErrorKind::Denied);
    for file in ["docs/p/approvals.json", "docs/p/new.json"] {
        let write = fs.write(&path(file), b"x", Base::Any).unwrap_err();
        assert!(matches!(write, WriteError::Port(e) if e.kind == PortErrorKind::Denied));
    }
    assert_eq!(
        std::fs::read_to_string(root.join(".polywright/local/pipeui/approvals.json")).unwrap(),
        "{}"
    );
    assert!(!root.join(".polywright/local/pipeui/new.json").exists());
}

#[cfg(unix)]
#[test]
fn a_listing_never_follows_a_linked_folder() {
    let temp = TempProject::named("t").with_file("src/a.rs", "a");
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), "s").unwrap();
    std::os::unix::fs::symlink(outside.path(), temp.path().join("out")).unwrap();
    std::os::unix::fs::symlink(temp.path(), temp.path().join("src/loop")).unwrap();
    let all = matching(temp.path(), &["**".to_owned()]);
    let paths: Vec<&str> = all.iter().map(|file| file.path.as_str()).collect();
    assert!(
        paths
            .iter()
            .all(|path| !path.starts_with("out/") && !path.starts_with("src/loop/")),
        "{paths:?}"
    );
}

#[test]
fn jobs_run_on_the_blocking_pool() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let spawner = BlockingSpawner {
        jobs: crate::pipeui::Jobs::untold(runtime.handle().clone()),
    };
    let (done, finished) = mpsc::channel();
    spawner.spawn("test", Box::new(move || done.send(()).unwrap()));
    finished
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
}
