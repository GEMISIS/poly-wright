use super::*;
use crate::icons::{HICOLOR_SIZES, ICNS, ICO, hicolor_path};
use crate::runner::mock::MockRunner;

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// A workspace root with a version, the committed icons (as stand-ins) and
/// built binaries for `target` under its own `target/` folder.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new(target: &Target, triple: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace.package]\nversion = \"1.2.3\"\n",
        )
        .unwrap();
        let icons = root.join(icons::ICONS_DIR);
        std::fs::create_dir_all(&icons).unwrap();
        std::fs::write(icons.join(ICNS), b"icns").unwrap();
        std::fs::write(icons.join(ICO), b"ico").unwrap();
        for size in HICOLOR_SIZES {
            let path = icons.join(hicolor_path(size));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("png {size}")).unwrap();
        }
        let bins = release_dir(&root.join("target"), triple);
        std::fs::create_dir_all(&bins).unwrap();
        for bin in target.bins() {
            std::fs::write(bins.join(target.exe(bin)), format!("{bin} binary")).unwrap();
        }
        Self { dir }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn runner(&self) -> MockRunner {
        let target = self.root().join("target").display().to_string();
        MockRunner::new().with_metadata(Some(serde_json::json!({ "target_directory": target })))
    }

    fn job(&self, target: Target) -> Job {
        let mode = PackageMode::default();
        prepare(&self.runner(), self.root(), target, false, &mode).unwrap()
    }
}

fn no_env(_: &str) -> Option<String> {
    None
}

#[test]
fn the_shipped_targets_parse_and_others_are_refused() {
    for (triple, os, label) in [
        (
            "aarch64-apple-darwin",
            Os::MacOs,
            "polywright-macos-arm64.dmg",
        ),
        ("x86_64-apple-darwin", Os::MacOs, "polywright-macos-x64.dmg"),
        (
            "x86_64-pc-windows-msvc",
            Os::Windows,
            "polywright-windows-x64.msi",
        ),
        (
            "x86_64-unknown-linux-gnu",
            Os::Linux,
            "polywright-linux-x64.AppImage",
        ),
        (
            "aarch64-unknown-linux-gnu",
            Os::Linux,
            "polywright-linux-arm64.AppImage",
        ),
    ] {
        let target = Target::parse(triple).unwrap();
        assert_eq!(target.os, os, "{triple}");
        assert_eq!(target.installer(), label);
        assert_eq!(target.triple, triple);
    }
    let err = Target::parse("riscv64gc-unknown-linux-gnu").unwrap_err();
    assert!(err.to_string().contains("`riscv64gc"), "{err}");
}

#[test]
fn this_machine_names_its_target() {
    assert_eq!(
        Target::host("macos", "aarch64").unwrap().triple,
        "aarch64-apple-darwin"
    );
    assert_eq!(
        Target::host("windows", "x86_64").unwrap().triple,
        "x86_64-pc-windows-msvc"
    );
    assert_eq!(
        Target::host("linux", "x86_64").unwrap().triple,
        "x86_64-unknown-linux-gnu"
    );
    assert!(Target::host("windows", "aarch64").is_err());
    assert!(Target::host("freebsd", "x86_64").is_err());
    assert_eq!(Os::parse("windows").unwrap().label(), "windows");
}

#[test]
fn windows_ships_the_launcher_beside_the_app() {
    let windows = Target::parse("x86_64-pc-windows-msvc").unwrap();
    assert_eq!(windows.bins(), vec![BIN, LAUNCHER_BIN]);
    assert_eq!(windows.exe(LAUNCHER_BIN), "polywright-app.exe");
    let mac = Target::parse("aarch64-apple-darwin").unwrap();
    assert_eq!(mac.bins(), vec![BIN]);
    assert_eq!(mac.exe(BIN), "polywright");
    assert_eq!(mac.stem(), "polywright-macos-arm64");
}

#[test]
fn package_parses_its_flags() {
    assert_eq!(PackageMode::parse(&[]).unwrap(), PackageMode::default());
    assert_eq!(
        PackageMode::parse(&args(&[
            "--target",
            "x86_64-apple-darwin",
            "--out",
            "dist",
            "--no-build"
        ]))
        .unwrap(),
        PackageMode {
            target: Some("x86_64-apple-darwin".to_owned()),
            out: Some(PathBuf::from("dist")),
            no_build: true,
        }
    );
    let err = PackageMode::parse(&args(&["--out"])).unwrap_err();
    assert!(err.to_string().contains("needs a value"), "{err}");
    let err = PackageMode::parse(&args(&["--bogus"])).unwrap_err();
    assert!(err.to_string().contains("`--bogus`"), "{err}");
}

#[test]
fn the_build_names_each_binary_and_the_target_when_given() {
    let windows = Target::parse("x86_64-pc-windows-msvc").unwrap();
    assert_eq!(
        build_args(&windows, Some("x86_64-pc-windows-msvc")),
        args(&[
            "build",
            "--release",
            "--bin",
            "polywright",
            "--bin",
            "polywright-app",
            "--target",
            "x86_64-pc-windows-msvc"
        ])
    );
    let mac = Target::parse("aarch64-apple-darwin").unwrap();
    assert_eq!(
        build_args(&mac, None),
        args(&["build", "--release", "--bin", "polywright"])
    );
    assert_eq!(
        release_dir(Path::new("/t"), Some("x")),
        Path::new("/t").join("x").join("release")
    );
    assert_eq!(
        release_dir(Path::new("/t"), None),
        Path::new("/t").join("release")
    );
    assert!(target_dir(&serde_json::json!({})).is_err());
}

#[test]
fn preparing_builds_unless_told_not_to_and_reads_the_version() {
    let mac = Target::parse("aarch64-apple-darwin").unwrap();
    let fixture = Fixture::new(&mac, Some("aarch64-apple-darwin"));
    let runner = fixture.runner();
    let mode = PackageMode {
        out: Some(fixture.root().join("dist")),
        ..PackageMode::default()
    };
    let job = prepare(&runner, fixture.root(), mac.clone(), true, &mode).unwrap();
    assert_eq!(job.version, "1.2.3");
    assert_eq!(
        job.binary(BIN),
        fixture
            .root()
            .join("target/aarch64-apple-darwin/release/polywright")
    );
    assert_eq!(
        job.installer(),
        fixture.root().join("dist/polywright-macos-arm64.dmg")
    );
    assert_eq!(
        runner.arg_lists(),
        vec![build_args(&mac, Some("aarch64-apple-darwin"))]
    );

    let quiet = fixture.runner();
    let no_build = PackageMode {
        no_build: true,
        ..PackageMode::default()
    };
    prepare(&quiet, fixture.root(), mac.clone(), true, &no_build).unwrap();
    assert!(quiet.calls.borrow().is_empty(), "nothing was built");

    let failing = fixture.runner().with_outcomes(vec![Ok(false)]);
    let err = prepare(&failing, fixture.root(), mac, true, &mode).unwrap_err();
    assert!(err.to_string().contains("cargo build"), "{err}");
}

#[cfg(unix)]
#[test]
fn a_tree_copies_with_its_links() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from");
    std::fs::create_dir_all(from.join("sub")).unwrap();
    std::fs::write(from.join("sub/file"), "hello").unwrap();
    symlink(Path::new("sub/file"), &from.join("link")).unwrap();
    let to = dir.path().join("to");
    copy_tree(&from, &to).unwrap();
    assert_eq!(
        std::fs::read_to_string(to.join("sub/file")).unwrap(),
        "hello"
    );
    assert_eq!(
        std::fs::read_link(to.join("link")).unwrap(),
        Path::new("sub/file")
    );
    assert!(copy_tree(&dir.path().join("missing"), &to.join("x")).is_err());
    assert!(symlink(Path::new("x"), &to.join("link")).is_err());
}

#[test]
fn a_fresh_dir_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("old"), "").unwrap();
    fresh_dir(&work).unwrap();
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);
}

#[test]
fn the_info_plist_declares_the_bundle() {
    let plist = macos::info_plist("1.2.3");
    for needle in [
        "<key>CFBundleIdentifier</key>\n\t<string>dev.polywright.app</string>",
        "<key>CFBundleExecutable</key>\n\t<string>polywright</string>",
        "<key>CFBundleShortVersionString</key>\n\t<string>1.2.3</string>",
        "<key>CFBundleVersion</key>\n\t<string>1.2.3</string>",
        "<key>CFBundleIconFile</key>\n\t<string>PolyWright.icns</string>",
        "<key>LSMinimumSystemVersion</key>\n\t<string>11.0</string>",
        "<key>NSHighResolutionCapable</key>\n\t<true/>",
        "<key>LSApplicationCategoryType</key>\n\t<string>public.app-category.developer-tools</string>",
        "<key>CFBundlePackageType</key>\n\t<string>APPL</string>",
    ] {
        assert!(plist.contains(needle), "{needle}\n{plist}");
    }
    assert!(plist.starts_with("<?xml"), "{plist}");
    assert!(plist.ends_with("</dict>\n</plist>\n"), "{plist}");
}

#[test]
fn the_bundle_holds_the_binary_the_icon_and_the_plist() {
    let mac = Target::parse("aarch64-apple-darwin").unwrap();
    let fixture = Fixture::new(&mac, None);
    let job = fixture.job(mac);
    let out = fixture.root().join("out");
    let app = macos::assemble(&out, &job.binary(BIN), &job.icons.join(ICNS), "1.2.3").unwrap();
    // A second assembly replaces the first.
    let app = macos::assemble(&out, &job.binary(BIN), &job.icons.join(ICNS), "1.2.3")
        .map(|again| {
            assert_eq!(again, app);
            again
        })
        .unwrap();
    let contents = app.join("Contents");
    assert_eq!(
        std::fs::read_to_string(contents.join("MacOS/polywright")).unwrap(),
        "polywright binary"
    );
    assert_eq!(
        std::fs::read(contents.join("Resources/PolyWright.icns")).unwrap(),
        b"icns"
    );
    assert_eq!(
        std::fs::read_to_string(contents.join("PkgInfo")).unwrap(),
        "APPL????"
    );
    assert!(
        std::fs::read_to_string(contents.join("Info.plist"))
            .unwrap()
            .contains("dev.polywright.app")
    );
}

#[test]
fn the_dmg_and_signature_arguments() {
    assert_eq!(
        macos::codesign_args(Path::new("/w/PolyWright.app")),
        args(&["--force", "--sign", "-", "/w/PolyWright.app"])
    );
    assert_eq!(
        macos::hdiutil_args(Path::new("/w/dmg"), Path::new("/o/p.dmg")),
        args(&[
            "create",
            "-volname",
            "PolyWright",
            "-srcfolder",
            "/w/dmg",
            "-fs",
            "HFS+",
            "-format",
            "UDZO",
            "-ov",
            "/o/p.dmg"
        ])
    );
}

#[cfg(unix)]
#[test]
fn a_dmg_is_the_signed_bundle_beside_an_applications_link() {
    let mac = Target::parse("aarch64-apple-darwin").unwrap();
    let fixture = Fixture::new(&mac, None);
    let job = fixture.job(mac);
    let runner = MockRunner::new();
    let dmg = macos::package(&runner, &job).unwrap();
    assert_eq!(dmg, job.installer());
    let staging = job.work.join("dmg");
    assert!(staging.join("PolyWright.app/Contents/Info.plist").is_file());
    assert_eq!(
        std::fs::read_link(staging.join("Applications")).unwrap(),
        Path::new("/Applications")
    );
    let calls = runner.calls.borrow();
    assert_eq!(calls[0].program, "codesign");
    assert_eq!(calls[1].program, "hdiutil");
    assert_eq!(calls[1].args, macos::hdiutil_args(&staging, &dmg));

    let unsigned = MockRunner::new().with_outcomes(vec![Ok(false)]);
    assert!(macos::package(&unsigned, &job).is_err());
    let no_image = MockRunner::new().with_outcomes(vec![Ok(true), Ok(false)]);
    let err = macos::package(&no_image, &job).unwrap_err();
    assert!(err.to_string().contains("hdiutil"), "{err}");
}

#[test]
fn the_msi_installs_per_user_with_a_shortcut_and_the_path() {
    let wxs = windows::wxs(
        "1.2.3",
        Path::new("C:/b & c"),
        Path::new("C:/i/PolyWright.ico"),
    );
    for needle in [
        r#"Version="1.2.3""#,
        r#"InstallScope="perUser""#,
        r#"InstallPrivileges="limited""#,
        r#"<Directory Id="LocalAppDataFolder">"#,
        r#"<Directory Id="UserPrograms" Name="Programs">"#,
        r#"<Directory Id="INSTALLFOLDER" Name="PolyWright" />"#,
        r#"Target="[INSTALLFOLDER]polywright-app.exe""#,
        r#"Arguments="/x [ProductCode]""#,
        r#"<Environment Id="UserPath" Name="PATH" Value="[INSTALLFOLDER]" Action="set" Part="last" System="no""#,
        r#"Root="HKCU""#,
        r#"Property Id="ARPPRODUCTICON""#,
        windows::UPGRADE_CODE,
        "b &amp; c",
    ] {
        assert!(wxs.contains(needle), "{needle}\n{wxs}");
    }
    assert_eq!(windows::xml_escape(r#"<"&">"#), "&lt;&quot;&amp;&quot;&gt;");
}

#[test]
fn wix_is_found_where_the_runner_installs_it() {
    let (candle, light) = windows::wix_tools(Some("/wix"));
    assert_eq!(Path::new(&candle), Path::new("/wix/bin/candle.exe"));
    assert_eq!(Path::new(&light), Path::new("/wix/bin/light.exe"));
    assert_eq!(
        windows::wix_tools(Some("")),
        ("candle".to_owned(), "light".to_owned())
    );
    assert_eq!(
        windows::wix_tools(None),
        ("candle".to_owned(), "light".to_owned())
    );
    assert_eq!(
        windows::candle_args(Path::new("a.wxs"), Path::new("a.wixobj")),
        args(&["-nologo", "-arch", "x64", "-out", "a.wixobj", "a.wxs"])
    );
    assert_eq!(
        windows::light_args(Path::new("a.wixobj"), Path::new("a.msi")),
        args(&[
            "-nologo",
            "-spdb",
            "-sice:ICE91",
            "-out",
            "a.msi",
            "a.wixobj"
        ])
    );
}

#[test]
fn an_msi_is_compiled_then_linked() {
    let win = Target::parse("x86_64-pc-windows-msvc").unwrap();
    let fixture = Fixture::new(&win, None);
    let job = fixture.job(win);
    let runner = MockRunner::new();
    let wix = |name: &str| (name == "WIX").then(|| "/wix".to_owned());
    let msi = windows::package(&runner, &job, &wix).unwrap();
    assert_eq!(msi, job.installer());
    assert!(
        std::fs::read_to_string(job.work.join("polywright.wxs"))
            .unwrap()
            .contains("perUser")
    );
    let calls = runner.calls.borrow();
    assert!(calls[0].program.ends_with("candle.exe"), "{calls:?}");
    assert!(calls[1].program.ends_with("light.exe"), "{calls:?}");

    let failing = MockRunner::new().with_outcomes(vec![Ok(false)]);
    let err = windows::package(&failing, &job, &no_env).unwrap_err();
    assert!(err.to_string().contains("`candle` failed"), "{err}");
}

#[test]
fn a_desktop_entry_quotes_what_it_must() {
    assert_eq!(linux::exec_quote("polywright"), "polywright");
    assert_eq!(
        linux::exec_quote("/home/a b/$x\"\\`"),
        "\"/home/a b/\\$x\\\"\\\\\\`\""
    );
    assert_eq!(linux::exec_quote(""), "\"\"");
    let entry = linux::desktop_entry("/home/a b/polywright");
    for needle in [
        "[Desktop Entry]\n",
        "Exec=\"/home/a b/polywright\"\n",
        "Icon=dev.polywright.app\n",
        "Terminal=false\n",
        "Categories=Development;IDE;\n",
        "StartupWMClass=dev.polywright.app\n",
    ] {
        assert!(entry.contains(needle), "{needle}\n{entry}");
    }
    assert_eq!(linux::desktop_file(), "dev.polywright.app.desktop");
    assert_eq!(
        linux::appimagetool_args("rt", Path::new("A.AppDir"), Path::new("o.AppImage")),
        args(&[
            "--no-appstream",
            "--runtime-file",
            "rt",
            "A.AppDir",
            "o.AppImage"
        ])
    );
}

#[cfg(unix)]
#[test]
fn an_appimage_is_made_from_a_complete_appdir() {
    let linux_x64 = Target::parse("x86_64-unknown-linux-gnu").unwrap();
    let fixture = Fixture::new(&linux_x64, None);
    let job = fixture.job(linux_x64);
    let runner = MockRunner::new();
    let tools = |name: &str| match name {
        linux::TOOL_VAR => Some("/tools/appimagetool".to_owned()),
        linux::RUNTIME_VAR => Some("/tools/runtime".to_owned()),
        _ => None,
    };
    let out = linux::package(&runner, &job, &tools).unwrap();
    assert_eq!(out, job.installer());
    let appdir = job.work.join("PolyWright.AppDir");
    assert_eq!(
        std::fs::read_link(appdir.join("AppRun")).unwrap(),
        Path::new("usr/bin/polywright")
    );
    assert_eq!(
        std::fs::read_link(appdir.join(".DirIcon")).unwrap(),
        Path::new("dev.polywright.app.png")
    );
    assert_eq!(
        std::fs::read_to_string(appdir.join("dev.polywright.app.png")).unwrap(),
        "png 256"
    );
    assert!(
        std::fs::read_to_string(appdir.join("usr/share/applications/dev.polywright.app.desktop"))
            .unwrap()
            .contains("Exec=polywright\n")
    );
    assert!(
        appdir
            .join("usr/share/icons/hicolor/48x48/apps/dev.polywright.app.png")
            .is_file()
    );
    let calls = runner.calls.borrow();
    assert_eq!(calls[0].program, "/tools/appimagetool");
    assert!(
        calls[0]
            .env
            .contains(&("ARCH".to_owned(), "x86_64".to_owned()))
    );
    assert!(
        calls[0]
            .env
            .contains(&("APPIMAGE_EXTRACT_AND_RUN".to_owned(), "1".to_owned()))
    );

    let failing = MockRunner::new().with_outcomes(vec![Ok(false)]);
    assert!(linux::package(&failing, &job, &tools).is_err());
}

#[test]
fn an_appimage_needs_its_tools_named() {
    let linux_x64 = Target::parse("x86_64-unknown-linux-gnu").unwrap();
    let fixture = Fixture::new(&linux_x64, None);
    let job = fixture.job(linux_x64);
    let err = linux::package(&MockRunner::new(), &job, &no_env).unwrap_err();
    assert!(err.to_string().contains("APPIMAGETOOL"), "{err}");
}

#[test]
fn an_installer_is_built_on_its_own_os() {
    let mac = Target::parse("aarch64-apple-darwin").unwrap();
    let fixture = Fixture::new(&mac, None);
    let mode = PackageMode {
        target: Some("x86_64-pc-windows-msvc".to_owned()),
        ..PackageMode::default()
    };
    let err = run_with(
        &fixture.runner(),
        fixture.root(),
        &mode,
        ("macos", "aarch64"),
        &no_env,
    )
    .unwrap_err();
    assert!(err.to_string().contains("built on windows"), "{err}");
}

#[cfg(unix)]
#[test]
fn packaging_this_machine_makes_its_installer() {
    let mac = Target::parse("aarch64-apple-darwin").unwrap();
    let fixture = Fixture::new(&mac, None);
    let runner = fixture.runner();
    let made = run_with(
        &runner,
        fixture.root(),
        &PackageMode::default(),
        ("macos", "aarch64"),
        &no_env,
    )
    .unwrap();
    assert_eq!(
        made,
        fixture
            .root()
            .join(DEFAULT_OUT)
            .join("polywright-macos-arm64.dmg")
    );
    let programs: Vec<String> = runner
        .calls
        .borrow()
        .iter()
        .map(|c| c.program.clone())
        .collect();
    assert_eq!(programs, vec!["cargo", "codesign", "hdiutil"]);
}

#[test]
fn packaging_reaches_the_windows_and_linux_packagers() {
    let win = Target::parse("x86_64-pc-windows-msvc").unwrap();
    let fixture = Fixture::new(&win, None);
    let runner = fixture.runner();
    run_with(
        &runner,
        fixture.root(),
        &PackageMode::default(),
        ("windows", "x86_64"),
        &no_env,
    )
    .unwrap();
    assert_eq!(runner.calls.borrow().last().unwrap().program, "light");

    let linux_x64 = Target::parse("x86_64-unknown-linux-gnu").unwrap();
    let fixture = Fixture::new(&linux_x64, None);
    let err = run_with(
        &fixture.runner(),
        fixture.root(),
        &PackageMode::default(),
        ("linux", "x86_64"),
        &no_env,
    )
    .unwrap_err();
    assert!(err.to_string().contains("APPIMAGETOOL"), "{err}");
}
