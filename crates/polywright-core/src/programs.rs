//! Finding an installed program by looking, never by running it: along
//! `PATH`, then in the folders the platform installs programs in
//! ([`install_folders`]), each name matched whatever its case. An engine
//! installed the usual way on a Mac is an app bundle
//! (`/Applications/<Name>.app/Contents/MacOS/<Name>`) on no `PATH`: live run
//! 12's setup said it wasn't installed, and live run 13's coder ran it by
//! its bare name in its shell three times, got `command not found` each
//! time, and never ran the game it was checking.
//!
//! Everything that runs a program here looks the same way: the Project
//! Creator's evidence ([`crate::evidence`]), a command's run (the panel
//! host's runner), and what an agent's shell is told to call
//! ([`shell_word`], [`callable`]): what one finds, the others can run.

use std::path::{Path, PathBuf};

/// The endings a program's file may have: none, or Windows' own.
pub const ENDINGS: [&str; 3] = ["", ".exe", ".cmd"];

/// The folders programs are installed in beyond `PATH`, for a user whose
/// home is `home`: on macOS, where apps are kept (`/Applications`, then
/// `~/Applications`), whose app bundles hold their programs.
#[cfg(target_os = "macos")]
pub fn install_folders(home: Option<&Path>) -> Vec<PathBuf> {
    let mine = home.map(|home| home.join("Applications"));
    std::iter::once(PathBuf::from("/Applications"))
        .chain(mine)
        .collect()
}

/// The folders programs are installed in beyond `PATH`, for a user whose
/// home is `home`: on Linux, `/opt`, the user's own `~/.local/bin`, snap's
/// and Flatpak's exported programs.
#[cfg(target_os = "linux")]
pub fn install_folders(home: Option<&Path>) -> Vec<PathBuf> {
    let mine = home.into_iter().flat_map(|home| {
        [
            home.join(".local/bin"),
            home.join(".local/share/flatpak/exports/bin"),
        ]
    });
    [
        PathBuf::from("/opt"),
        PathBuf::from("/snap/bin"),
        PathBuf::from("/var/lib/flatpak/exports/bin"),
    ]
    .into_iter()
    .chain(mine)
    .collect()
}

/// The folders programs are installed in beyond `PATH`: on Windows, the
/// Program Files folders and the user's local programs.
#[cfg(windows)]
pub fn install_folders(home: Option<&Path>) -> Vec<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join("AppData").join("Local")));
    let named = ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from);
    let local = local
        .into_iter()
        .flat_map(|local| [local.join("Programs"), local]);
    named.chain(local).collect()
}

/// The folders programs are installed in beyond `PATH`: none on a platform
/// PolyWright knows no install folders of.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn install_folders(_home: Option<&Path>) -> Vec<PathBuf> {
    Vec::new()
}

/// `program` as found: on `PATH` (the folders `path`), else installed in
/// one of `folders` ([`installed`]).
pub fn find(program: &str, path: &[PathBuf], folders: &[PathBuf]) -> Option<PathBuf> {
    on_path(program, path).or_else(|| installed(program, folders))
}

/// `program` in one of the folders `path`, with any of [`ENDINGS`],
/// whatever its case, when it is a file the system can run.
pub fn on_path(program: &str, path: &[PathBuf]) -> Option<PathBuf> {
    path.iter()
        .flat_map(|dir| file_named(dir, program))
        .find(|candidate| runnable(candidate))
}

/// `program`'s file installed in one of `folders`, each name matched
/// whatever its case, the first of these found:
/// - an app bundle's: `<Program>.app/Contents/MacOS/<program>`;
/// - the folder's own file: `<program>` (with any of [`ENDINGS`]), or one
///   exported by an app id that ends in it (Flatpak's
///   `org.example.Program`);
/// - a program's own folder's: `<Program>/<program>` or
///   `<Program>/bin/<program>` (`/opt`, Program Files).
pub fn installed(program: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    let bundle = format!("{program}.app");
    folders
        .iter()
        .flat_map(|dir| {
            let bundles = named(dir, &bundle)
                .into_iter()
                .flat_map(|found| file_named(&found.join("Contents").join("MacOS"), program));
            let own = file_named(dir, program)
                .into_iter()
                .chain(exported(dir, program));
            let folders = named(dir, program).into_iter().flat_map(|found| {
                let mut files = file_named(&found, program);
                files.extend(file_named(&found.join("bin"), program));
                files
            });
            bundles.chain(own).chain(folders).collect::<Vec<_>>()
        })
        .find(|candidate| runnable(candidate))
}

/// How an agent's shell calls `program`: by its bare name when it is on
/// `PATH`, else by its full path ([`shell_quote`]d); `None` when it isn't
/// installed.
pub fn shell_word(program: &str, path: &[PathBuf], folders: &[PathBuf]) -> Option<String> {
    if on_path(program, path).is_some() {
        return Some(program.to_string());
    }
    installed(program, folders).map(|found| shell_quote(&found.display().to_string()))
}

/// `command` as an agent's shell runs it: its program, when it names one
/// bare ([`program_of`]) that is installed off `PATH`, called by its full
/// path ([`shell_word`]); as it is otherwise.
pub fn callable(command: &str, path: &[PathBuf], folders: &[PathBuf]) -> String {
    let Some(program) = program_of(command) else {
        return command.to_string();
    };
    match shell_word(program, path, folders) {
        Some(word) => {
            let rest = command
                .trim_start()
                .strip_prefix(program)
                .unwrap_or_default();
            format!("{word}{rest}")
        }
        None => command.to_string(),
    }
}

/// The program `command` names bare, first: its first word, when it is a
/// name and not a path, a variable or an assignment.
pub fn program_of(command: &str) -> Option<&str> {
    let first = command.split_whitespace().next()?;
    let bare = first
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.+".contains(c));
    (bare && !first.starts_with('.')).then_some(first)
}

/// `text` as one word of a POSIX shell's command line: as it is when it
/// holds nothing the shell reads, else in single quotes.
pub fn shell_quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+:@%,=".contains(c));
    match plain {
        true => text.to_string(),
        false => format!("'{}'", text.replace('\'', r"'\''")),
    }
}

/// The files in `dir` named `program` with any of [`ENDINGS`], whatever
/// their case, in name order.
fn file_named(dir: &Path, program: &str) -> Vec<PathBuf> {
    ENDINGS
        .iter()
        .flat_map(|ending| named(dir, &format!("{program}{ending}")))
        .collect()
}

/// The files in `dir` exported under an app id ending in `program`
/// (`org.example.Program`: at least two dots, the last part its name).
fn exported(dir: &Path, program: &str) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .filter(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parts: Vec<&str> = name.split('.').collect();
            parts.len() > 2 && parts[parts.len() - 1].eq_ignore_ascii_case(program)
        })
        .collect()
}

/// What `dir` holds named `name`, whatever its case, in name order.
fn named(dir: &Path, name: &str) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|found| found.to_string_lossy().eq_ignore_ascii_case(name))
        })
        .collect()
}

/// What `dir` holds, in name order; nothing when it can't be read.
fn entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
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
