//! Files bound to a task's workspace: tool state generated in that copy,
//! which holds the copy's own absolute path and so works nowhere else.
//!
//! A build tool run inside a workspace (a configure step, a cache, a
//! compile database) writes the folder it ran in into its files. Landed in
//! the project, they point at a copy that is gone once the task ends, and
//! break the project's own builds. So landing leaves out every added or
//! changed file whose bytes hold the workspace's path in any of the forms
//! [`Needles::of`] makes, whatever tool wrote it and whatever its folder is
//! called.
//!
//! Each file is read in chunks of [`CHUNK`] bytes, each searched with
//! `memchr`'s substring finder, keeping the last few bytes of one chunk
//! before the next so a path split across two chunks is still found: the
//! memory a scan takes is bounded, whatever the file's size.
//!
//! A file larger than [`SCAN_CAP`] is not read at all: a compiled program
//! or an archive can run to gigabytes, and reading every one a task built
//! would make landing slow. Such a file is left out only when a file in its
//! folder, or a folder above it, was found to hold the path in the same
//! landing: a build folder is told by its small files (its cache, its
//! scripts), and the large ones there were built with them. A large file
//! with no such neighbour lands, as it would have before.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use memchr::memmem::Finder;

/// How many bytes a scan reads at a time.
pub(crate) const CHUNK: usize = 64 * 1024;

/// The largest file read whole: 8 MiB, past any cache or script a build
/// tool writes, short of the programs and archives it builds.
pub(crate) const SCAN_CAP: u64 = 8 * 1024 * 1024;

/// The shortest form of a path searched for: anything shorter would match
/// by chance.
const SHORTEST: usize = 4;

/// The forms a workspace's path may take inside a file.
pub(crate) struct Needles {
    /// A finder per form.
    finders: Vec<Finder<'static>>,
    /// The longest form's length in bytes.
    longest: usize,
}

impl Needles {
    /// The forms of the paths `dirs` (the workspace's folder as given, and
    /// as landing keeps it): each as it is and canonicalised (symbolic
    /// links resolved, so `/var` and `/private/var` are both found), and
    /// each of those with `/` separators, JSON-escaped (`\/`, and `\\` for
    /// a Windows separator), and with its spaces percent-encoded as a URL
    /// has them. A `file://` URL holds the plain form, so it is found too.
    pub(crate) fn of(dirs: &[&Path]) -> Self {
        let mut forms: BTreeSet<String> = BTreeSet::new();
        for dir in dirs {
            let plain = dir.to_string_lossy().into_owned();
            let canonical = dunce::canonicalize(dir)
                .ok()
                .map(|dir| dir.to_string_lossy().into_owned());
            for base in std::iter::once(plain).chain(canonical) {
                let forward = base.replace('\\', "/");
                forms.insert(forward.replace('/', "\\/"));
                forms.insert(base.replace('\\', "\\\\"));
                forms.insert(forward.replace(' ', "%20"));
                forms.insert(forward);
                forms.insert(base);
            }
        }
        let forms: Vec<String> = forms
            .into_iter()
            .filter(|form| form.len() >= SHORTEST)
            .collect();
        Self {
            longest: forms.iter().map(String::len).max().unwrap_or_default(),
            finders: forms
                .iter()
                .map(|form| Finder::new(form.as_bytes()).into_owned())
                .collect(),
        }
    }

    /// Whether `bytes` hold any of the forms.
    fn in_bytes(&self, bytes: &[u8]) -> bool {
        self.finders
            .iter()
            .any(|finder| finder.find(bytes).is_some())
    }

    /// Whether the file at `file` holds any of the forms, read `chunk` bytes
    /// at a time. A file that cannot be read holds none: landing reads it
    /// again, and says why it cannot.
    pub(crate) fn in_file(&self, file: &Path, chunk: usize) -> bool {
        if self.finders.is_empty() {
            return false;
        }
        let Ok(mut reader) = File::open(file) else {
            return false;
        };
        let keep = self.longest - 1;
        let mut buffer = vec![0_u8; chunk + keep];
        let mut carried = 0;
        loop {
            let read = match buffer.get_mut(carried..).map(|rest| reader.read(rest)) {
                Some(Ok(read)) if read > 0 => read,
                _ => return false,
            };
            let end = carried + read;
            let filled = buffer.get(..end).unwrap_or_default();
            if self.in_bytes(filled) {
                return true;
            }
            let tail = keep.min(end);
            buffer.copy_within(end - tail..end, 0);
            carried = tail;
        }
    }
}

/// Which of `paths`, files in the workspace folder `work`, are bound to
/// the workspace: those of at most [`SCAN_CAP`] bytes that hold one of
/// `needles`' forms, and the larger ones in a folder at or below one that
/// holds such a file. A path that is not a file there (a removal) is never
/// bound.
pub(crate) fn bound(
    work: &Path,
    paths: &[&str],
    needles: &Needles,
    chunk: usize,
    cap: u64,
) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut large = Vec::new();
    for path in paths {
        let file = work.join(path);
        let meta = std::fs::metadata(&file).ok().filter(|meta| meta.is_file());
        let Some(meta) = meta else {
            continue;
        };
        if meta.len() > cap {
            large.push(*path);
        } else if needles.in_file(&file, chunk) {
            found.insert(path.to_string());
        }
    }
    let folders: BTreeSet<&str> = found.iter().filter_map(|path| folder(path)).collect();
    let large: Vec<String> = large
        .into_iter()
        .filter(|path| within(path, &folders))
        .map(str::to_string)
        .collect();
    found.extend(large);
    // A configure step's cache bound to the copy marks its folder as that
    // tool's build tree: every file there was generated with it, the ones
    // that happen not to hold the path too (a compiler probe, a progress
    // count).
    let trees: BTreeSet<&str> = found
        .iter()
        .filter(|path| TREE_MARKERS.contains(&name(path)))
        .filter_map(|path| folder(path))
        .collect();
    let built: Vec<String> = paths
        .iter()
        .filter(|path| within(path, &trees) && work.join(path).is_file())
        .map(|path| path.to_string())
        .collect();
    found.extend(built);
    found
}

/// The files a build tool's configure step writes at the top of its build
/// tree, holding the folder it ran in: one bound to the workspace marks
/// its folder as generated, whole.
pub(crate) const TREE_MARKERS: &[&str] = &["CMakeCache.txt", "build.ninja", "config.status"];

/// Whether `path` is in one of `folders`, or a folder below one.
fn within(path: &str, folders: &BTreeSet<&str>) -> bool {
    let mut at = folder(path);
    while let Some(dir) = at {
        if folders.contains(dir) {
            return true;
        }
        at = folder(dir);
    }
    false
}

/// The file name of `path`.
fn name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// The folder `path` is in, or `None` at the top: a file there says
/// nothing of the project's other top-level files.
fn folder(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(folder, _)| folder)
}

/// What a task's result says about the files left out of its landing:
/// how many, by the top folder each is in, such as "Left out 214 generated
/// files tied to the task's copy (build/…)."; `None` when none were.
pub fn left_out_note(paths: &[String]) -> Option<String> {
    let (first, rest) = paths.split_first()?;
    let place = match rest.is_empty() {
        true => first.clone(),
        false => {
            let tops: BTreeSet<String> = paths
                .iter()
                .map(|path| match path.split_once('/') {
                    Some((top, _)) => format!("{top}/…"),
                    None => path.clone(),
                })
                .collect();
            tops.into_iter().collect::<Vec<_>>().join(", ")
        }
    };
    let files = match paths.len() {
        1 => "file",
        _ => "files",
    };
    Some(format!(
        "Left out {} generated {files} tied to the task's copy ({place}).",
        paths.len()
    ))
}

#[cfg(test)]
mod tests;
