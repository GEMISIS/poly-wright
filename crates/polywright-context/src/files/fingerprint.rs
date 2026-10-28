//! Telling cheaply whether a part's file changed: each file's size and
//! modification time are remembered with the SHA-256 they last hashed to,
//! and a file is hashed again only when they change.

use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;

use leviath_core::mime::sha256_hex;

/// What a file looked like when it was last hashed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    /// Its size.
    len: u64,
    /// When it was last modified, where the OS says.
    modified: Option<SystemTime>,
    /// Its SHA-256 then.
    sha256: String,
}

/// The project files' fingerprints, by project-relative path.
#[derive(Debug, Default)]
pub struct Fingerprints {
    /// Each file's, as last hashed.
    stamps: HashMap<String, Stamp>,
}

impl Fingerprints {
    /// The SHA-256 of the file `path` in the project at `root`, when it is
    /// not `recorded`: `None` when it still is, or when it is not there.
    /// Hashes it only when its size or modification time changed since it
    /// last hashed to `recorded`.
    pub fn changed(&mut self, root: &Path, path: &str, recorded: &str) -> Option<String> {
        let Ok(meta) = std::fs::metadata(root.join(path)) else {
            self.stamps.remove(path);
            return None;
        };
        let (len, modified) = (meta.len(), meta.modified().ok());
        let same = |stamp: &Stamp| stamp.len == len && stamp.modified == modified;
        if let Some(stamp) = self.stamps.get(path)
            && same(stamp)
            && stamp.sha256 == recorded
        {
            return None;
        }
        let Ok(bytes) = std::fs::read(root.join(path)) else {
            self.stamps.remove(path);
            return None;
        };
        let sha256 = sha256_hex(&bytes);
        self.stamps.insert(
            path.to_owned(),
            Stamp {
                len,
                modified,
                sha256: sha256.clone(),
            },
        );
        (sha256 != recorded).then_some(sha256)
    }

    /// Forget `path`'s fingerprint, so it is hashed the next time.
    pub fn forget(&mut self, path: &str) {
        self.stamps.remove(path);
    }

    /// The SHA-256 `path` last hashed to, when it has been.
    pub fn known(&self, path: &str) -> Option<&str> {
        self.stamps.get(path).map(|stamp| stamp.sha256.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polywright_testkit::TempProject;

    #[test]
    fn a_file_is_hashed_once_until_it_changes() {
        let temp = TempProject::new().with_file("a.txt", "one");
        let one = sha256_hex(b"one");
        let mut prints = Fingerprints::default();
        assert_eq!(prints.changed(temp.path(), "a.txt", &one), None);
        assert_eq!(prints.known("a.txt"), Some(one.as_str()));
        // Unchanged on disk: not read again (a stamp that matches answers).
        assert_eq!(prints.changed(temp.path(), "a.txt", &one), None);
        std::fs::write(temp.path().join("a.txt"), "three").unwrap();
        let three = sha256_hex(b"three");
        assert_eq!(
            prints.changed(temp.path(), "a.txt", &one),
            Some(three.clone())
        );
        // The record caught up: unchanged now.
        assert_eq!(prints.changed(temp.path(), "a.txt", &three), None);
    }

    #[test]
    fn a_record_that_names_other_bytes_is_hashed_again() {
        let temp = TempProject::new().with_file("a.txt", "one");
        let one = sha256_hex(b"one");
        let mut prints = Fingerprints::default();
        assert_eq!(prints.changed(temp.path(), "a.txt", &one), None);
        // A record edited by hand names another version: the file is not it.
        assert_eq!(prints.changed(temp.path(), "a.txt", "other"), Some(one));
    }

    #[test]
    fn a_missing_file_is_not_a_change_and_is_forgotten() {
        let temp = TempProject::new().with_file("a.txt", "one");
        let mut prints = Fingerprints::default();
        prints.changed(temp.path(), "a.txt", "x");
        std::fs::remove_file(temp.path().join("a.txt")).unwrap();
        assert_eq!(prints.changed(temp.path(), "a.txt", "x"), None);
        assert_eq!(prints.known("a.txt"), None);
    }

    #[test]
    fn a_forgotten_file_is_hashed_again() {
        let temp = TempProject::new().with_file("a.txt", "one");
        let mut prints = Fingerprints::default();
        prints.changed(temp.path(), "a.txt", "x");
        assert!(prints.known("a.txt").is_some());
        prints.forget("a.txt");
        assert_eq!(prints.known("a.txt"), None);
    }

    #[test]
    fn a_folder_where_a_file_was_is_not_a_change() {
        let temp = TempProject::new().with_dir("d");
        let mut prints = Fingerprints::default();
        assert_eq!(prints.changed(temp.path(), "d", "x"), None);
        assert_eq!(prints.known("d"), None);
    }
}
