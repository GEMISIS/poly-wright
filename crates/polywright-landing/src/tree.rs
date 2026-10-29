//! Files on disk: which of a project's files landing copies and changes,
//! walking them, and reading and writing them safely.
//!
//! Paths are relative to a root, with `/` separators, as
//! [`polywright_core::landing::FileChange`] names them.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::fs::{self, Permissions};
use std::io::{ErrorKind, Write};
use std::path::{Component, Path};
use std::sync::atomic::{AtomicU64, Ordering};

use ignore::WalkBuilder;
use polywright_core::landing::LandError;

/// The folder of panels kept on this machine. It is under
/// `.polywright/local/`, which landing otherwise leaves alone, and which
/// `.polywright/.gitignore` lists, so it is walked on its own.
pub(crate) const LOCAL_PANELS: &str = ".polywright/local/panels";

/// The folders of panels, walked with no ignore rules: a panel and the
/// assets in its folder are PolyWright's, so a project's ignore file meant
/// for its own files (`build/`, say) never hides them.
const PANEL_FOLDERS: [&str; 2] = [".polywright/panels", LOCAL_PANELS];

/// PolyWright's own state under `.polywright/`, which landing never copies
/// or changes. `local` is here too, apart from [`LOCAL_PANELS`].
const OWN_STATE: [&str; 4] = ["conversations", "tasks", "worktrees", "local"];

/// The first line of a `CACHEDIR.TAG` file, by the Cache Directory
/// Tagging Specification: a folder holding one is a tool's cache (Cargo's
/// `target/`, say), never the project's own files.
pub(crate) const CACHE_TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55";

/// Whether `dir` is a folder a tool tagged as its cache: it holds a
/// `CACHEDIR.TAG` that begins with [`CACHE_TAG`].
fn tagged_cache(dir: &Path) -> bool {
    fs::read(dir.join("CACHEDIR.TAG")).is_ok_and(|tag| tag.starts_with(CACHE_TAG.as_bytes()))
}

/// [`LandError::Io`] for `action` on `path`.
pub(crate) fn io(action: &str, path: &str, error: impl Display) -> LandError {
    LandError::Io {
        action: action.to_string(),
        path: path.to_string(),
        message: error.to_string(),
    }
}

/// Whether the path made of `parts` is one landing leaves alone: `.git`
/// anywhere, or PolyWright's own state other than the local panels. Letter
/// case does not matter, since macOS and Windows ignore it there: `.GIT/hooks`
/// is `.git/hooks` on their disks.
pub(crate) fn excluded<S: AsRef<str>>(parts: &[S]) -> bool {
    let lower: Vec<String> = parts
        .iter()
        .map(|part| part.as_ref().to_ascii_lowercase())
        .collect();
    let parts: Vec<&str> = lower.iter().map(String::as_str).collect();
    if parts.contains(&".git") {
        return true;
    }
    match parts.as_slice() {
        [".polywright", "local", "panels", ..] => false,
        [".polywright", own, ..] => OWN_STATE.contains(own),
        _ => false,
    }
}

/// [`LandError::Refused`] unless `path` names a project file landing may
/// change: relative, with no `.` or `..` parts, and not [`excluded`].
pub(crate) fn check(path: &str) -> Result<(), LandError> {
    let parts: Vec<&str> = path.split('/').collect();
    let plain = Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    let named = parts
        .iter()
        .all(|part| !part.is_empty() && *part != "." && *part != "..");
    match plain && named && !excluded(&parts) {
        true => Ok(()),
        false => Err(LandError::Refused(path.to_string())),
    }
}

/// [`LandError::Refused`] unless `path` under `root` is a regular file, or
/// nothing yet, in a folder that stays inside `root` once symbolic links
/// are followed: landing reads and writes only regular files inside the
/// project and the workspace, never through a link.
pub(crate) fn plain(root: &Path, path: &str) -> Result<(), LandError> {
    let file = root.join(path);
    let regular = file
        .symlink_metadata()
        .ok()
        .is_none_or(|meta| meta.is_file());
    let within = fs::canonicalize(root).map_err(|error| io("read", path, error))?;
    let folder = file
        .ancestors()
        .skip(1)
        .find(|dir| dir.symlink_metadata().is_ok())
        .unwrap_or(root);
    let inside = fs::canonicalize(folder).is_ok_and(|real| real.starts_with(&within));
    (regular && inside)
        .then_some(())
        .ok_or_else(|| LandError::Refused(path.to_string()))
}

/// [`check`] every one of `paths`.
pub(crate) fn check_all(paths: &[String]) -> Result<(), LandError> {
    paths.iter().try_for_each(|path| check(path))
}

/// The parts of `path` below `root`.
fn parts(root: &Path, path: &Path) -> Vec<String> {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect()
}

/// Every file under `root` landing copies, by relative path: what the
/// ignore files under it leave in (read the way git reads them, whether or
/// not `root` is a repository), less what is [`excluded`] and the folders a
/// tool tagged as its cache ([`CACHE_TAG`]), plus every file
/// in the [`PANEL_FOLDERS`] whatever the ignore files say (still less what
/// is [`excluded`]). Symbolic links are left out.
pub(crate) fn project_files(root: &Path) -> Result<BTreeSet<String>, LandError> {
    let base = root.to_path_buf();
    let walk = WalkBuilder::new(root)
        .hidden(false)
        .parents(false)
        .ignore(true)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(move |entry| {
            let cache =
                entry.file_type().is_some_and(|kind| kind.is_dir()) && tagged_cache(entry.path());
            !cache && !excluded(&parts(&base, entry.path()))
        })
        .build();
    let mut files = BTreeSet::new();
    walk.into_iter()
        .try_for_each(|entry| {
            entry
                .map(|entry| {
                    if entry.file_type().is_some_and(|kind| kind.is_file()) {
                        files.insert(parts(root, entry.path()).join("/"));
                    }
                })
                .map_err(|error| io("read", &root.display().to_string(), error))
        })
        .and_then(|()| {
            PANEL_FOLDERS.iter().try_for_each(|folder| {
                plain_files(&root.join(folder)).map(|panels| {
                    files.extend(
                        panels
                            .into_iter()
                            .map(|path| format!("{folder}/{path}"))
                            .filter(|path| !excluded(&path.split('/').collect::<Vec<_>>())),
                    );
                })
            })
        })
        .map(|()| files)
}

/// Whether landing leaves a file at `path` under `root` out, whether or
/// not one is there: the rule the walk of a project's files goes by, read
/// for one path. It is in `.git` or PolyWright's own state; or, outside
/// PolyWright's panel folders, a folder on its way is a tool's cache (it
/// holds a `CACHEDIR.TAG`), or the ignore files of the folders on its way
/// (`.ignore` over `.gitignore`, a deeper folder's over its parent's) leave
/// it or a folder on its way out. So a reference
/// into an engine's cache (`res://.godot/imported/a.ctex`, under a
/// `.gitignore`d `/.godot/`) names a file that is never the project's own.
#[must_use]
pub fn skips(root: &Path, path: &str) -> bool {
    let names: Vec<&str> = path.split('/').filter(|name| !name.is_empty()).collect();
    if excluded(&names) {
        return true;
    }
    let panels = PANEL_FOLDERS
        .iter()
        .any(|folder| path.starts_with(&format!("{folder}/")));
    if panels {
        return false;
    }
    let mut rules: Vec<ignore::gitignore::Gitignore> = Vec::new();
    let mut dir = root.to_path_buf();
    for (at, name) in names.iter().enumerate() {
        for file in [".gitignore", ".ignore"] {
            let mut rule = ignore::gitignore::GitignoreBuilder::new(&dir);
            if dir.join(file).is_file() {
                // A line that isn't a pattern is passed over, as the walk does.
                let _ = rule.add(dir.join(file));
                rules.extend(rule.build().ok());
            }
        }
        let here = dir.join(name);
        let folder = at + 1 < names.len();
        let said = rules
            .iter()
            .rev()
            .map(|rule| rule.matched(&here, folder))
            .find(|said| !said.is_none());
        if said.is_some_and(|said| said.is_ignore()) || (folder && tagged_cache(&here)) {
            return true;
        }
        dir = here;
    }
    false
}

/// Every file under `dir`, by relative path, with no rule left out but
/// symbolic links; none when there is no `dir`.
pub(crate) fn plain_files(dir: &Path) -> Result<BTreeSet<String>, LandError> {
    let mut files = BTreeSet::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        let here = dir.join(&folder);
        let entries = match fs::read_dir(&here) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(io("read", &here.display().to_string(), error)),
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = match folder.is_empty() {
                true => name,
                false => format!("{folder}/{name}"),
            };
            let kind = entry.file_type().ok();
            if kind.is_some_and(|kind| kind.is_dir()) {
                folders.push(path);
            } else if kind.is_some_and(|kind| kind.is_file()) {
                files.insert(path);
            }
        }
    }
    Ok(files)
}

/// The bytes of the file at `file` (`path` in errors), or `None` when there
/// is no file there.
pub(crate) fn read(file: &Path, path: &str) -> Result<Option<Vec<u8>>, LandError> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(io("read", path, error)),
    }
}

/// The permissions of the file at `file`, when it is there.
pub(crate) fn permissions(file: &Path) -> Option<Permissions> {
    fs::metadata(file).ok().map(|meta| meta.permissions())
}

/// Copy `from` to `to` (`path` in errors), copy-on-write where the
/// filesystem can, replacing what is at `to` and making its folders.
pub(crate) fn copy(from: &Path, to: &Path, path: &str) -> Result<(), LandError> {
    remove(to, path)
        .and_then(|()| {
            fs::create_dir_all(to.parent().unwrap_or(to)).map_err(|error| io("copy", path, error))
        })
        .and_then(|()| {
            reflink_copy::reflink_or_copy(from, to)
                .map(drop)
                .map_err(|error| io("copy", path, error))
        })
}

/// Remove the file at `file` (`path` in errors); a file that is not there
/// is fine.
pub(crate) fn remove(file: &Path, path: &str) -> Result<(), LandError> {
    match fs::remove_file(file) {
        Err(error) if file.symlink_metadata().is_ok() => Err(io("remove", path, error)),
        _ => Ok(()),
    }
}

/// Make the folder `dir`, with the folders above it that are missing, for
/// this user alone where the system has such permissions (`0o700` on
/// Unix). A `dir` that is there already is made private too. Workspaces
/// and landing history hold copies of the project, so no one else reads
/// them.
pub(crate) fn private_dir(dir: &Path) -> Result<(), LandError> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    owner_only(&mut builder);
    builder
        .create(dir)
        .and_then(|()| restrict(dir))
        .map_err(|error| io("make", &dir.display().to_string(), error))
}

/// Folders `builder` makes are for this user alone.
#[cfg(unix)]
fn owner_only(builder: &mut fs::DirBuilder) {
    use std::os::unix::fs::DirBuilderExt;
    builder.mode(0o700);
}

/// Windows folders take their permissions from the folder they are in,
/// which is this user's own data folder.
#[cfg(windows)]
fn owner_only(_builder: &mut fs::DirBuilder) {}

/// Make the folder `dir` this user's alone.
#[cfg(unix)]
fn restrict(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, Permissions::from_mode(0o700))
}

/// Windows folders keep the permissions they were given.
#[cfg(windows)]
fn restrict(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Remove the folder `dir` and everything in it; a folder that is not
/// there is fine.
pub(crate) fn remove_tree(dir: &Path) -> Result<(), LandError> {
    match fs::remove_dir_all(dir) {
        Err(error) if dir.symlink_metadata().is_ok() => {
            Err(io("remove", &dir.display().to_string(), error))
        }
        _ => Ok(()),
    }
}

/// Remove the folders that hold `file`, up to (not including) `root`, as
/// long as they are empty.
pub(crate) fn prune(root: &Path, file: &Path) {
    let mut folder = file.parent();
    while let Some(dir) = folder.filter(|dir| *dir != root && dir.starts_with(root)) {
        if fs::remove_dir(dir).is_err() {
            break;
        }
        folder = dir.parent();
    }
}

/// Tells this process's temporary files apart.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `file` (`path` in errors) all at once: into a new file
/// beside it, given `mode` when there is one (otherwise a new file's usual
/// permissions), then renamed over it. Its folders are made as needed.
pub(crate) fn write(
    file: &Path,
    bytes: &[u8],
    mode: Option<Permissions>,
    path: &str,
) -> Result<(), LandError> {
    let folder = file.parent().unwrap_or(file);
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let serial = TEMPORARY.fetch_add(1, Ordering::SeqCst);
    let temporary = folder.join(format!(
        ".{name}.polywright-{}-{serial}",
        std::process::id()
    ));
    let written = fs::create_dir_all(folder)
        .and_then(|()| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
        })
        .and_then(|mut out| out.write_all(bytes).and_then(|()| out.sync_all()))
        .and_then(|()| mode.map_or(Ok(()), |mode| fs::set_permissions(&temporary, mode)))
        .and_then(|()| fs::rename(&temporary, file));
    written.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        io("write", path, error)
    })
}

/// Write `bytes` to `file`, or remove it for `None` along with the folders
/// that were only there for it, up to `root`.
pub(crate) fn put(
    root: &Path,
    file: &Path,
    bytes: Option<&[u8]>,
    mode: Option<Permissions>,
    path: &str,
) -> Result<(), LandError> {
    match bytes {
        Some(bytes) => write(file, bytes, mode, path),
        None => remove(file, path).map(|()| prune(root, file)),
    }
}

#[cfg(test)]
mod tests;
