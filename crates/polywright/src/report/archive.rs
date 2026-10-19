//! The zips: writing a report's, and reading the ones `lev rage` makes.
//!
//! A report's files sit at the top of its zip (`README.md`,
//! `conversations/<id>.jsonl`, …), so a conversation is always under
//! `conversations/` in the zip, where the bug filer looks for one.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// One file in a report: its path inside the zip, with `/` separators,
/// and its bytes.
pub type Entry = (String, Vec<u8>);

/// Write `entries` into a new zip at `path`. Every file is readable by its
/// owner only. An existing zip is never replaced.
pub fn write(path: &Path, entries: &[Entry]) -> io::Result<()> {
    let mut zip = ZipWriter::new(File::create_new(path)?);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o600);
    entries
        .iter()
        .try_for_each(|(name, bytes)| {
            zip.start_file(name.as_str(), options)
                .map_err(io::Error::other)
                .and_then(|()| zip.write_all(bytes))
        })
        .and_then(|()| zip.finish().map(drop).map_err(io::Error::other))
}

/// Every file in the zip at `path`, by its path in the zip, skipping
/// folders and any name that would leave the folder it is unpacked into.
pub fn read(path: &Path) -> io::Result<Vec<Entry>> {
    let mut zip =
        File::open(path).and_then(|file| ZipArchive::new(file).map_err(io::Error::other))?;
    let all: io::Result<Vec<Option<Entry>>> = (0..zip.len())
        .map(|index| {
            zip.by_index(index)
                .map_err(io::Error::other)
                .and_then(|mut file| {
                    let name = file.enclosed_name().filter(|_| !file.is_dir());
                    let mut bytes = Vec::new();
                    file.read_to_end(&mut bytes)
                        .map(|_| name.map(|name| (slashed(&name), bytes)))
                })
        })
        .collect();
    all.map(|all| all.into_iter().flatten().collect())
}

/// `name` written with `/` between its parts.
fn slashed(name: &Path) -> String {
    let parts: Vec<String> = name
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

/// `entries` without the one folder they all sit in, as `lev rage` packs
/// them (`leviath-rage-1/setup/a.json` is `setup/a.json`); unchanged when
/// they do not all share one.
pub fn without_top_folder(entries: Vec<Entry>) -> Vec<Entry> {
    let top = |name: &str| name.split_once('/').map(|(top, _)| top.to_string());
    let first = entries.first().and_then(|(name, _)| top(name));
    let shared = first.filter(|first| {
        entries
            .iter()
            .all(|(name, _)| top(name).as_ref() == Some(first))
    });
    match shared {
        Some(folder) => entries
            .into_iter()
            .map(|(name, bytes)| {
                let inner = name.get(folder.len() + 1..).unwrap_or_default();
                (inner.to_string(), bytes)
            })
            .collect(),
        None => entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_reads_back_as_it_was_written() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("r.zip");
        let entries = vec![
            ("README.md".to_string(), b"# hi".to_vec()),
            ("conversations/conv_1.jsonl".to_string(), b"{}".to_vec()),
        ];
        write(&path, &entries).unwrap();
        assert_eq!(read(&path).unwrap(), entries);
        assert!(
            write(&path, &entries).is_err(),
            "an existing zip is never replaced"
        );
    }

    #[test]
    fn folders_and_names_that_escape_are_skipped() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("odd.zip");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        let options = SimpleFileOptions::default();
        zip.add_directory("top/sub/", options).unwrap();
        zip.start_file("../escape.txt", options).unwrap();
        zip.write_all(b"no").unwrap();
        zip.start_file("top/loose.txt", options).unwrap();
        zip.write_all(b"yes").unwrap();
        zip.finish().unwrap();
        assert_eq!(
            read(&path).unwrap(),
            [("top/loose.txt".to_string(), b"yes".to_vec())]
        );
    }

    #[test]
    fn a_missing_or_broken_zip_is_an_error() {
        let temp = tempfile::tempdir().unwrap();
        assert!(read(&temp.path().join("none.zip")).is_err());
        let broken = temp.path().join("broken.zip");
        std::fs::write(&broken, "not a zip").unwrap();
        assert!(read(&broken).is_err());
        assert!(write(&temp.path().join("no/such/dir.zip"), &[]).is_err());
    }

    fn named(names: &[&str]) -> Vec<Entry> {
        names
            .iter()
            .map(|name| (name.to_string(), Vec::new()))
            .collect()
    }

    #[test]
    fn only_a_folder_every_file_shares_is_taken_off() {
        let names = |entries: Vec<Entry>| -> Vec<String> {
            entries.into_iter().map(|(name, _)| name).collect()
        };
        assert_eq!(
            names(without_top_folder(named(&[
                "rage/a.json",
                "rage/setup/b.json"
            ]))),
            ["a.json", "setup/b.json"]
        );
        assert_eq!(
            names(without_top_folder(named(&["rage/a.json", "README.md"]))),
            ["rage/a.json", "README.md"]
        );
        assert_eq!(
            names(without_top_folder(named(&["rage/a.json", "other/b.json"]))),
            ["rage/a.json", "other/b.json"]
        );
        assert!(without_top_folder(Vec::new()).is_empty());
    }
}
