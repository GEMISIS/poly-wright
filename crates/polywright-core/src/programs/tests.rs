//! Tests for finding installed programs.

use std::fs;

use super::*;

/// Write `path` (under `root`), runnable when `run` says so.
fn program(root: &Path, path: &str, run: bool) -> PathBuf {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "#!/bin/sh\necho ran \"$@\"\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if run { 0o755 } else { 0o644 };
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }
    path
}

#[cfg(unix)]
#[test]
fn a_program_is_found_on_path_then_where_it_is_installed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin = root.join("bin");
    let apps = root.join("Applications");
    // Live run 12's machine: an engine as an app, on no PATH.
    let zebra = program(root, "Applications/Zebra.app/Contents/MacOS/Zebra", true);
    program(root, "Applications/Okapi.app/Contents/MacOS/Okapi", false);
    program(root, "Applications/Krita.app/Contents/MacOS/other", true);
    program(root, "Applications/gimp/Contents/MacOS/gimp", true);
    let make = program(root, "bin/make", true);
    program(root, "bin/notes", false);
    let path = [root.join("missing"), bin.clone()];
    let in_apps = [root.join("nowhere"), apps.clone()];
    assert_eq!(find("zebra", &path, &in_apps), Some(zebra.clone()));
    assert_eq!(find("ZEBRA", &[], &in_apps), Some(zebra));
    assert_eq!(find("make", &path, &in_apps), Some(make.clone()));
    assert_eq!(find("MAKE", &path, &[]), Some(make));
    // Not runnable, no program of its name, or no bundle: not found.
    for missing in ["okapi", "krita", "gimp", "notes", "ffmpeg"] {
        assert_eq!(find(missing, &path, &in_apps), None, "{missing}");
    }
    // On PATH first, whatever the bundles hold.
    let first = program(root, "bin/zebra", true);
    assert_eq!(find("zebra", &path, &in_apps), Some(first));
    // Windows' endings count on PATH.
    let cmd = program(root, "bin/pnpm.cmd", true);
    assert_eq!(on_path("pnpm", &path), Some(cmd));
    assert!(!runnable(&bin));
}

#[cfg(unix)]
#[test]
fn a_program_is_found_in_its_own_folder_or_exported_by_its_app_id() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let opt = root.join("opt");
    let exports = root.join("exports");
    // `/opt/<Program>/<program>`, `/opt/<Program>/bin/<program>`, Program
    // Files' `<Program>\<program>.exe`, a folder's own file, and Flatpak's
    // export by app id.
    let gnu = program(root, "opt/Gnu/gnu", true);
    let ibex = program(root, "opt/ibex/bin/ibex", true);
    let yak = program(root, "opt/Yak/yak.exe", true);
    let lynx = program(root, "opt/lynx", true);
    let tapir = program(root, "exports/org.example.Tapir", true);
    program(root, "exports/Tapir.desktop", true);
    let folders = [opt, exports];
    assert_eq!(installed("gnu", &folders), Some(gnu));
    assert_eq!(installed("ibex", &folders), Some(ibex));
    assert_eq!(installed("yak", &folders), Some(yak));
    assert_eq!(installed("lynx", &folders), Some(lynx));
    assert_eq!(installed("tapir", &folders), Some(tapir));
    assert_eq!(installed("desktop", &folders), None);
    assert_eq!(installed("moose", &folders), None);
}

#[cfg(unix)]
#[test]
fn an_agents_shell_calls_a_program_off_path_by_its_full_path() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let apps = root.join("My Apps");
    let zebra = program(root, "My Apps/Zebra.app/Contents/MacOS/Zebra", true);
    program(root, "bin/make", true);
    let path = [root.join("bin")];
    let folders = [apps];
    let quoted = shell_quote(&zebra.display().to_string());
    assert!(quoted.starts_with('\''), "{quoted}");
    assert_eq!(shell_word("zebra", &path, &folders), Some(quoted.clone()));
    assert_eq!(
        shell_word("make", &path, &folders),
        Some("make".to_string())
    );
    assert_eq!(shell_word("moose", &path, &folders), None);
    assert_eq!(
        callable("  zebra --headless --quit", &path, &folders),
        format!("{quoted} --headless --quit")
    );
    // A program on PATH, not installed, by path, or after an assignment is
    // left as it is.
    for command in [
        "make test",
        "moose run",
        "./run.sh",
        "FOO=1 zebra",
        "",
        ".hidden",
    ] {
        assert_eq!(callable(command, &path, &folders), command, "{command}");
    }
    // The rewritten command runs from a shell whose PATH lacks it.
    let ran = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(callable("zebra --check", &path, &folders))
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "ran --check\n");
}

#[test]
fn a_shell_word_is_quoted_only_when_the_shell_would_read_it() {
    assert_eq!(shell_quote("/usr/bin/make"), "/usr/bin/make");
    assert_eq!(shell_quote("/A b/c"), "'/A b/c'");
    assert_eq!(shell_quote("it's"), r"'it'\''s'");
    assert_eq!(shell_quote(""), "''");
    assert_eq!(program_of("cargo test"), Some("cargo"));
    assert_eq!(program_of("$HOME/x"), None);
    assert_eq!(program_of("   "), None);
}

#[cfg(target_os = "macos")]
#[test]
fn apps_are_kept_in_applications_and_the_users_own() {
    let home = Path::new("/Users/someone");
    assert_eq!(
        install_folders(Some(home)),
        [PathBuf::from("/Applications"), home.join("Applications")]
    );
    assert_eq!(install_folders(None), [PathBuf::from("/Applications")]);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_installs_in_opt_the_users_bin_snap_and_flatpak() {
    let home = Path::new("/home/someone");
    assert_eq!(
        install_folders(Some(home)),
        [
            PathBuf::from("/opt"),
            PathBuf::from("/snap/bin"),
            PathBuf::from("/var/lib/flatpak/exports/bin"),
            home.join(".local/bin"),
            home.join(".local/share/flatpak/exports/bin"),
        ]
    );
    assert_eq!(install_folders(None).len(), 3);
}

#[cfg(windows)]
#[test]
fn windows_installs_in_program_files_and_local_programs() {
    let folders = install_folders(Some(Path::new(r"C:\Users\someone")));
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let local = local.unwrap_or_else(|| PathBuf::from(r"C:\Users\someone\AppData\Local"));
    assert!(folders.contains(&local.join("Programs")), "{folders:?}");
    assert!(folders.contains(&local), "{folders:?}");
}
