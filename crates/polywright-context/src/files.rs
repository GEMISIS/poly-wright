//! Small file operations the stores share: whole-file writes that are atomic,
//! reads that treat a missing file as "nothing yet", and one-write appends;
//! and the project files' [fingerprints](fingerprint), which tell the
//! [external edits](external) made to them.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub mod bindings;
pub mod external;
pub mod fingerprint;

pub use bindings::BrokenBinding;
pub use external::{Edited, RecordProblem, Report, StaleCopy};

/// The file's contents, or `None` when it does not exist.
pub fn read_if_exists(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Replace `path` with `contents` so a reader sees either the old file or the
/// new one, never a half-written one: write a temporary file next to it,
/// flush it to disk, then rename it over `path`. Creates `path`'s parent
/// directories first. On failure the temporary file is removed.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = temp_path(path);
    let result = std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))
        .and_then(|()| std::fs::File::create(&temp))
        .and_then(|mut file| file.write_all(contents).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&temp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// Append `line` and a newline to `path`, creating it (and its parent
/// directories) if needed, in a single write to a file opened for appending,
/// so concurrent appends never interleave within a line.
///
/// The parents matter for a fresh clone of a project that commits
/// `.polywright/`: its git-ignored `conversations/` is not there yet.
///
/// A file whose last line was torn (a crash part way through a write) is
/// ended first, so the new line is not run into the torn one and lost
/// with it.
pub fn append_line(path: &Path, line: &str) -> io::Result<()> {
    let mut buffer = String::with_capacity(line.len() + 2);
    buffer.push_str(line);
    buffer.push('\n');
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))
        .and_then(|()| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .read(true)
                .open(path)
        })
        .and_then(|mut file| {
            if torn(&mut file) {
                buffer.insert(0, '\n');
            }
            file.write_all(buffer.as_bytes())
        })
}

/// Whether `file` has a last byte and it is not a newline (an empty file,
/// or one whose end can't be read, is not torn).
fn torn(file: &mut std::fs::File) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let mut last = [0_u8; 1];
    file.seek(SeekFrom::End(-1))
        .and_then(|_| file.read_exact(&mut last))
        .is_ok_and(|()| last != *b"\n")
}

/// A temporary name in `path`'s directory, unique within this process and
/// hidden by a leading dot: `.settings.toml.<pid>.<n>.tmp`.
fn temp_path(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use polywright_testkit::TempProject;

    #[test]
    fn a_missing_file_reads_as_none() {
        let temp = TempProject::new();
        assert_eq!(read_if_exists(&temp.path().join("nope")).unwrap(), None);
    }

    #[test]
    fn an_existing_file_reads_its_text() {
        let temp = TempProject::new().with_file("a.txt", "hello");
        assert_eq!(
            read_if_exists(&temp.path().join("a.txt")).unwrap(),
            Some("hello".to_string())
        );
    }

    #[test]
    fn a_directory_does_not_read_as_missing() {
        let temp = TempProject::new().with_dir("d");
        read_if_exists(&temp.path().join("d")).unwrap_err();
    }

    #[test]
    fn an_atomic_write_creates_parents_and_replaces_the_file() {
        let temp = TempProject::new();
        let path = temp.path().join("a").join("b.toml");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        let names: Vec<_> = std::fs::read_dir(temp.path().join("a"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["b.toml"], "no temporary file is left behind");
    }

    #[test]
    fn a_failed_atomic_write_leaves_no_temporary_file() {
        // A directory where the file should go: the rename onto it fails on
        // every OS, after the temporary file was written.
        let temp = TempProject::new().with_dir("taken");
        write_atomic(&temp.path().join("taken"), b"x").unwrap_err();
        let names: Vec<_> = std::fs::read_dir(temp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["taken"]);
    }

    #[test]
    fn appends_add_whole_lines() {
        let temp = TempProject::new();
        let path = temp.path().join("log.jsonl");
        append_line(&path, "{}").unwrap();
        append_line(&path, "[]").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n[]\n");
    }

    #[test]
    fn an_append_after_a_torn_line_starts_a_line_of_its_own() {
        let temp = TempProject::new().with_file("log.jsonl", "{}\n{\"torn");
        let path = temp.path().join("log.jsonl");
        append_line(&path, "[]").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n{\"torn\n[]\n");
    }

    #[test]
    fn an_append_creates_missing_parent_directories() {
        let temp = TempProject::new();
        let path = temp
            .path()
            .join("state")
            .join("conversations")
            .join("c.jsonl");
        append_line(&path, "{}").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n");
    }

    #[test]
    fn an_append_under_a_file_fails() {
        let temp = TempProject::new().with_file("taken", "");
        append_line(&temp.path().join("taken").join("c.jsonl"), "{}").unwrap_err();
    }

    #[test]
    fn temporary_names_are_hidden_and_unique() {
        let path = Path::new("dir").join("settings.toml");
        let first = temp_path(&path);
        let second = temp_path(&path);
        assert_ne!(first, second);
        assert_eq!(first.parent(), Some(Path::new("dir")));
        let name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with(".settings.toml."), "{name}");
        assert!(name.ends_with(".tmp"), "{name}");
    }
}
