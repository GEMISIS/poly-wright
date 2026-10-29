//! Tests for finding installed programs.

use std::fs;

use super::*;

/// Write `path` (under `root`), runnable when `run` says so.
fn program(root: &Path, path: &str, run: bool) -> PathBuf {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "#!/bin/sh\n").unwrap();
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
fn a_program_is_found_on_path_then_in_an_app_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let bin = root.join("bin");
    let apps = root.join("Applications");
    // Live run 12's machine: Godot as an app, on no PATH.
    let godot = program(root, "Applications/Godot.app/Contents/MacOS/Godot", true);
    program(
        root,
        "Applications/Blender.app/Contents/MacOS/Blender",
        false,
    );
    program(root, "Applications/Krita.app/Contents/MacOS/other", true);
    program(root, "Applications/gimp/Contents/MacOS/gimp", true);
    let make = program(root, "bin/make", true);
    program(root, "bin/notes", false);
    let path = [root.join("missing"), bin.clone()];
    let in_apps = [root.join("nowhere"), apps.clone()];
    assert_eq!(find("godot", &path, &in_apps), Some(godot.clone()));
    assert_eq!(find("GODOT", &[], &in_apps), Some(godot));
    assert_eq!(find("make", &path, &in_apps), Some(make));
    // Not runnable, no executable of its name, or no bundle: not found.
    for missing in ["blender", "krita", "gimp", "notes", "ffmpeg"] {
        assert_eq!(find(missing, &path, &in_apps), None, "{missing}");
    }
    // On PATH first, whatever the bundles hold.
    let first = program(root, "bin/godot", true);
    assert_eq!(find("godot", &path, &in_apps), Some(first));
    // Windows' endings count on PATH.
    let cmd = program(root, "bin/pnpm.cmd", true);
    assert_eq!(on_path("pnpm", &path), Some(cmd));
    assert!(!runnable(&bin));
}

#[cfg(target_os = "macos")]
#[test]
fn apps_are_kept_in_applications_and_the_users_own() {
    let home = Path::new("/Users/someone");
    assert_eq!(
        app_folders(Some(home)),
        [PathBuf::from("/Applications"), home.join("Applications")]
    );
    assert_eq!(app_folders(None), [PathBuf::from("/Applications")]);
}
