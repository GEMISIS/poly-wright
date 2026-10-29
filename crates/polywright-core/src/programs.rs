//! Finding an installed program by looking, never by running it: along
//! `PATH`, then in the app bundles of the folders apps are kept in (on
//! macOS, `/Applications` and `~/Applications`). Godot installed the usual
//! way on a Mac is `/Applications/Godot.app/Contents/MacOS/Godot`, on no
//! `PATH`: live run 12's setup said it wasn't installed, and its Playtest
//! panel's Run button said so too.
//!
//! The Project Creator's evidence ([`crate::evidence`]) and a command's
//! run (the panel host's runner) both look here, so what one finds the
//! other can run.

use std::path::{Path, PathBuf};

/// The endings a program on `PATH` may have: none, or Windows' own.
pub const ENDINGS: [&str; 3] = ["", ".exe", ".cmd"];

/// The folders apps are kept in, for a user whose home is `home`: on
/// macOS, `/Applications` then `~/Applications`.
#[cfg(target_os = "macos")]
pub fn app_folders(home: Option<&Path>) -> Vec<PathBuf> {
    let mine = home.map(|home| home.join("Applications"));
    std::iter::once(PathBuf::from("/Applications"))
        .chain(mine)
        .collect()
}

/// The folders apps are kept in: none outside macOS.
#[cfg(not(target_os = "macos"))]
pub fn app_folders(_home: Option<&Path>) -> Vec<PathBuf> {
    Vec::new()
}

/// `program` as found: on `PATH` (the folders `path`), else in an app
/// bundle in one of `apps`.
pub fn find(program: &str, path: &[PathBuf], apps: &[PathBuf]) -> Option<PathBuf> {
    on_path(program, path).or_else(|| in_bundles(program, apps))
}

/// `program` in one of the folders `path`, with any of [`ENDINGS`], when
/// it is a file the system can run.
pub fn on_path(program: &str, path: &[PathBuf]) -> Option<PathBuf> {
    path.iter()
        .flat_map(|dir| ENDINGS.map(|ending| dir.join(format!("{program}{ending}"))))
        .find(|candidate| runnable(candidate))
}

/// `program`'s executable in an app bundle in one of `apps`: a bundle
/// named `program.app` whose `Contents/MacOS` holds a runnable file named
/// `program`, both names matched whatever their case.
pub fn in_bundles(program: &str, apps: &[PathBuf]) -> Option<PathBuf> {
    let bundle = format!("{program}.app");
    apps.iter()
        .flat_map(|dir| named(dir, &bundle))
        .flat_map(|found| named(&found.join("Contents").join("MacOS"), program))
        .find(|candidate| runnable(candidate))
}

/// What `dir` holds named `name`, whatever its case, in name order.
fn named(dir: &Path, name: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(name)
        })
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

/// Whether `path` is a file the system can run.
#[cfg(unix)]
pub fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// Whether `path` is a file the system can run.
#[cfg(not(unix))]
pub fn runnable(path: &Path) -> bool {
    path.is_file() || path.with_extension("exe").is_file()
}

#[cfg(test)]
mod tests;
