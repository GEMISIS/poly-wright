//! The zips: writing a report's, and reading the ones `lev rage` makes.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// One file in a report: its path inside the report's folder, and its
/// bytes.
pub type Entry = (String, Vec<u8>);

/// Write `entries` into a new zip at `path`, each under `folder/`, so the
/// zip unpacks into one folder. Every file is readable by its owner only.
pub fn write(path: &Path, folder: &str, entries: &[Entry]) -> io::Result<()> {
    let mut zip = ZipWriter::new(File::create_new(path)?);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o600);
    entries
        .iter()
        .try_for_each(|(name, bytes)| {
            zip.start_file(format!("{folder}/{name}"), options)
                .map_err(io::Error::other)
                .and_then(|()| zip.write_all(bytes))
        })
        .and_then(|()| zip.finish().map(drop).map_err(io::Error::other))
}

/// Every file in the zip at `path`, with the zip's own top folder taken off
/// its path (`lev rage` puts everything under one), skipping folders and
/// any name that would leave the folder it is unpacked into.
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
                        .map(|_| name.map(|name| (inner_path(&name), bytes)))
                })
        })
        .collect();
    all.map(|all| all.into_iter().flatten().collect())
}

/// `name` without its first folder, written with `/`: `rage-1/setup/a.json`
/// is `setup/a.json`. A name with no folder is kept as it is.
fn inner_path(name: &Path) -> String {
    let parts: Vec<String> = name
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    match parts.as_slice() {
        [only] => only.clone(),
        [_, rest @ ..] => rest.join("/"),
        [] => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_unpacks_into_one_folder_and_reads_back_without_it() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("r.zip");
        let entries = vec![
            ("README.md".to_string(), b"# hi".to_vec()),
            ("logs/polywright.log".to_string(), b"line".to_vec()),
        ];
        write(&path, "report-1", &entries).unwrap();
        assert_eq!(read(&path).unwrap(), entries);
        assert!(
            write(&path, "again", &entries).is_err(),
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
        zip.start_file("loose.txt", options).unwrap();
        zip.write_all(b"yes").unwrap();
        zip.finish().unwrap();
        assert_eq!(
            read(&path).unwrap(),
            [("loose.txt".to_string(), b"yes".to_vec())]
        );
    }

    #[test]
    fn a_missing_or_broken_zip_is_an_error() {
        let temp = tempfile::tempdir().unwrap();
        assert!(read(&temp.path().join("none.zip")).is_err());
        let broken = temp.path().join("broken.zip");
        std::fs::write(&broken, "not a zip").unwrap();
        assert!(read(&broken).is_err());
        assert!(write(&temp.path().join("no/such/dir.zip"), "x", &[]).is_err());
    }

    #[test]
    fn the_inner_path_drops_the_top_folder() {
        assert_eq!(inner_path(Path::new("rage/setup/a.json")), "setup/a.json");
        assert_eq!(inner_path(Path::new("README.md")), "README.md");
        assert_eq!(inner_path(Path::new("")), "");
    }
}
