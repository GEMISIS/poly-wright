use super::*;
use crate::icons::{self, HICOLOR_SIZES, ICNS, hicolor_path};
use crate::package::release_dir;
use crate::runner::mock::MockRunner;

/// A workspace with a version, stand-in icons and built binaries for
/// `target` in `target/release`, plus an empty folder to install into.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new(target: &Target) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        let icons = root.join(icons::ICONS_DIR);
        std::fs::create_dir_all(&icons).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace.package]\nversion = \"1.2.3\"\n",
        )
        .unwrap();
        std::fs::write(icons.join(ICNS), b"icns").unwrap();
        std::fs::write(icons.join(ICO), b"ico").unwrap();
        for size in HICOLOR_SIZES {
            let path = icons.join(hicolor_path(size));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"png").unwrap();
        }
        let bins = release_dir(&root.join("target"), None);
        std::fs::create_dir_all(&bins).unwrap();
        for bin in target.bins() {
            std::fs::write(bins.join(target.exe(bin)), format!("{bin} build")).unwrap();
        }
        std::fs::create_dir_all(dir.path().join("dest")).unwrap();
        Self { dir }
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("repo")
    }

    fn dest(&self) -> PathBuf {
        self.dir.path().join("dest")
    }

    fn runner(&self) -> MockRunner {
        let target = self.root().join("target").display().to_string();
        MockRunner::new().with_metadata(Some(serde_json::json!({ "target_directory": target })))
    }

    fn install(&self, runner: &MockRunner, host: (&str, &str)) -> Result<Vec<String>> {
        let mode = InstallMode {
            dest: Some(self.dest()),
        };
        let path = |name: &str| (name == "PATH").then(|| "/usr/bin".to_owned());
        run_with(runner, &self.root(), &mode, host, &path, &writable)
    }
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn install_parses_an_optional_dest() {
    assert_eq!(InstallMode::parse(&[]).unwrap(), InstallMode::default());
    assert_eq!(
        InstallMode::parse(&args(&["--dest", "/tmp/r"])).unwrap(),
        InstallMode {
            dest: Some(PathBuf::from("/tmp/r"))
        }
    );
    let err = InstallMode::parse(&args(&["--dest"])).unwrap_err();
    assert!(err.to_string().contains("needs a folder"), "{err}");
    let err = InstallMode::parse(&args(&["--bogus"])).unwrap_err();
    assert!(err.to_string().contains("`--bogus`"), "{err}");
}

#[test]
fn a_dest_stands_for_every_root() {
    let roots = Roots::new(Os::Windows, Some(Path::new("/r")), &|_| None).unwrap();
    assert!(roots.test_root);
    assert_eq!(roots.system, Path::new("/r"));
    assert_eq!(roots.home, Path::new("/r"));
    assert_eq!(roots.local_data, Path::new("/r/AppData/Local"));
    assert_eq!(roots.data, Path::new("/r/AppData/Roaming"));
    let mac = Roots::new(Os::MacOs, Some(Path::new("/r")), &|_| None).unwrap();
    assert_eq!(mac.data, Path::new("/r/.local/share"));
}

#[test]
fn the_real_roots_come_from_the_environment() {
    let env = |name: &str| match name {
        "HOME" => Some("/home/sam".to_owned()),
        "USERPROFILE" => Some("C:/Users/sam".to_owned()),
        "LOCALAPPDATA" => Some("C:/Users/sam/AppData/Local".to_owned()),
        "APPDATA" => Some("C:/Users/sam/AppData/Roaming".to_owned()),
        _ => None,
    };
    let linux = Roots::new(Os::Linux, None, &env).unwrap();
    assert!(!linux.test_root);
    assert_eq!(linux.system, Path::new("/"));
    assert_eq!(linux.data, Path::new("/home/sam/.local/share"));
    let windows = Roots::new(Os::Windows, None, &env).unwrap();
    assert_eq!(windows.home, Path::new("C:/Users/sam"));
    assert_eq!(windows.local_data, Path::new("C:/Users/sam/AppData/Local"));

    let xdg = |name: &str| match name {
        "XDG_DATA_HOME" => Some("/data".to_owned()),
        other => env(other),
    };
    assert_eq!(
        Roots::new(Os::Linux, None, &xdg).unwrap().data,
        Path::new("/data")
    );
    let err = Roots::new(Os::MacOs, None, &|_| None).unwrap_err();
    assert!(err.to_string().contains("HOME"), "{err}");
    assert!(
        Roots::new(Os::Windows, None, &|name| (name == "USERPROFILE")
            .then(String::new))
        .is_err()
    );
}

#[test]
fn macos_uses_the_system_folders_only_when_writable() {
    let roots = Roots {
        system: PathBuf::from("/"),
        home: PathBuf::from("/Users/sam"),
        local_data: PathBuf::new(),
        data: PathBuf::new(),
        test_root: false,
    };
    assert_eq!(
        mac_places(&roots, &|_| true),
        (
            PathBuf::from("/Applications"),
            PathBuf::from("/usr/local/bin")
        )
    );
    assert_eq!(
        mac_places(&roots, &|_| false),
        (
            PathBuf::from("/Users/sam/Applications"),
            PathBuf::from("/Users/sam/.local/bin")
        )
    );
}

#[test]
fn windows_installs_where_the_msi_does() {
    let roots = Roots::new(Os::Windows, Some(Path::new("/r")), &|_| None).unwrap();
    let (programs, start_menu) = windows_places(&roots);
    assert_eq!(programs, Path::new("/r/AppData/Local/Programs/PolyWright"));
    assert_eq!(
        start_menu,
        Path::new("/r/AppData/Roaming/Microsoft/Windows/Start Menu/Programs")
    );
}

#[test]
fn a_folder_is_writable_when_a_file_can_be_made_there() {
    let dir = tempfile::tempdir().unwrap();
    assert!(writable(dir.path()));
    assert!(!dir.path().join(".polywright-install-probe").exists());
    assert!(!writable(&dir.path().join("missing")));
}

#[test]
fn a_path_hint_appears_only_when_needed() {
    let dir = Path::new("/home/sam/.local/bin");
    let joined = std::env::join_paths([Path::new("/usr/bin"), dir]).unwrap();
    assert_eq!(path_hint(dir, joined.to_str()), None);
    let hint = path_hint(dir, Some("/usr/bin")).unwrap();
    assert!(
        hint.contains("export PATH=\"/home/sam/.local/bin:$PATH\""),
        "{hint}"
    );
    assert!(path_hint(dir, None).is_some());
}

#[test]
fn the_powershell_is_quoted() {
    assert_eq!(ps_quote("it's"), "'it''s'");
    let script = shortcut_script(
        Path::new("/s/PolyWright.lnk"),
        Path::new("/p/polywright-app.exe"),
        Path::new("/p/PolyWright.ico"),
    );
    assert!(
        script.contains("CreateShortcut('/s/PolyWright.lnk')"),
        "{script}"
    );
    assert!(
        script.contains("$s.TargetPath = '/p/polywright-app.exe'"),
        "{script}"
    );
    assert!(script.contains("$s.WorkingDirectory = '/p'"), "{script}");
    assert!(
        script.contains("$s.IconLocation = '/p/PolyWright.ico'"),
        "{script}"
    );
    let path = user_path_script(Path::new("/p"));
    assert!(path.contains("-contains '/p'"), "{path}");
    assert!(path.contains("'User')"), "{path}");
}

#[test]
fn removing_takes_files_links_and_folders_and_ignores_nothing_there() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("folder");
    std::fs::create_dir_all(folder.join("inner")).unwrap();
    remove(&folder).unwrap();
    assert!(!folder.exists());
    let file = dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    remove(&file).unwrap();
    assert!(!file.exists());
    remove(&dir.path().join("missing")).unwrap();
}

#[cfg(unix)]
#[test]
fn macos_installs_the_bundle_and_links_the_cli_replacing_old_copies() {
    let mac = Target::host("macos", "aarch64").unwrap();
    let fixture = Fixture::new(&mac);
    // An installer-made copy and an old link are already there.
    let old = fixture.dest().join("Applications/PolyWright.app/Contents");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("stale"), "").unwrap();
    std::fs::create_dir_all(fixture.dest().join(".local/bin")).unwrap();
    std::fs::write(fixture.dest().join(".local/bin/polywright"), "old").unwrap();

    let runner = fixture.runner();
    let report = fixture.install(&runner, ("macos", "aarch64")).unwrap();
    let app = fixture.dest().join("Applications/PolyWright.app");
    let binary = app.join("Contents/MacOS/polywright");
    assert_eq!(
        std::fs::read_to_string(&binary).unwrap(),
        "polywright build"
    );
    assert!(!app.join("Contents/stale").exists());
    assert_eq!(
        std::fs::read_link(fixture.dest().join(".local/bin/polywright")).unwrap(),
        binary
    );
    assert_eq!(report[0], format!("app: {}", app.display()));
    assert!(report[1].starts_with("cli: "), "{report:?}");
    assert!(report[2].contains("not on your PATH"), "{report:?}");
    let programs: Vec<String> = runner
        .calls
        .borrow()
        .iter()
        .map(|c| c.program.clone())
        .collect();
    assert_eq!(programs, vec!["cargo", "codesign"]);
}

#[cfg(unix)]
#[test]
fn linux_installs_the_cli_its_desktop_entry_and_icons() {
    let linux_x64 = Target::host("linux", "x86_64").unwrap();
    let fixture = Fixture::new(&linux_x64);
    let report = fixture
        .install(&fixture.runner(), ("linux", "x86_64"))
        .unwrap();
    let binary = fixture.dest().join(".local/bin/polywright");
    assert_eq!(
        std::fs::read_to_string(&binary).unwrap(),
        "polywright build"
    );
    let entry = std::fs::read_to_string(
        fixture
            .dest()
            .join(".local/share/applications/dev.polywright.app.desktop"),
    )
    .unwrap();
    assert!(
        entry.contains(&format!("Exec={}\n", binary.display())),
        "{entry}"
    );
    assert!(
        fixture
            .dest()
            .join(".local/share/icons/hicolor/256x256/apps/dev.polywright.app.png")
            .is_file()
    );
    assert_eq!(report.len(), 4, "{report:?}");
    // Installing again replaces everything.
    fixture
        .install(&fixture.runner(), ("linux", "x86_64"))
        .unwrap();
}

#[test]
fn windows_installs_the_programs_and_a_shortcut_but_leaves_the_path_under_a_dest() {
    let win = Target::host("windows", "x86_64").unwrap();
    let fixture = Fixture::new(&win);
    let runner = fixture.runner();
    let report = fixture.install(&runner, ("windows", "x86_64")).unwrap();
    let programs = fixture.dest().join("AppData/Local/Programs/PolyWright");
    for name in ["polywright.exe", "polywright-app.exe", "PolyWright.ico"] {
        assert!(programs.join(name).is_file(), "{name}");
    }
    assert_eq!(report[2], "PATH: unchanged (--dest)");
    let calls = runner.calls.borrow();
    assert_eq!(calls.len(), 2, "the build, then the shortcut: {calls:?}");
    assert_eq!(calls[1].program, "powershell");
    assert!(calls[1].args[3].contains("CreateShortcut"), "{calls:?}");
}

#[test]
fn windows_adds_the_path_entry_for_a_real_install() {
    let win = Target::host("windows", "x86_64").unwrap();
    let fixture = Fixture::new(&win);
    let real = fixture.dest();
    let env = |name: &str| match name {
        "USERPROFILE" | "LOCALAPPDATA" | "APPDATA" => Some(real.display().to_string()),
        _ => None,
    };
    let runner = fixture.runner();
    let report = run_with(
        &runner,
        &fixture.root(),
        &InstallMode::default(),
        ("windows", "x86_64"),
        &env,
        &writable,
    )
    .unwrap();
    assert!(report[2].starts_with("PATH: "), "{report:?}");
    let calls = runner.calls.borrow();
    assert_eq!(calls.len(), 3);
    assert!(
        calls[2].args[3].contains("SetEnvironmentVariable"),
        "{calls:?}"
    );

    let failing = fixture.runner().with_outcomes(vec![Ok(true), Ok(false)]);
    let err = fixture
        .install(&failing, ("windows", "x86_64"))
        .unwrap_err();
    assert!(err.to_string().contains("the shortcut"), "{err}");
}
