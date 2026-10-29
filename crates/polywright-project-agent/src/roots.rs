//! What the project's code writes before a path from the project's root:
//! its root prefix (`asset://`, `/`), a setting of the project
//! ([`ProjectManifest::root_prefix`]), never a constant of PolyWright's.
//!
//! An engine or a web server reads paths from the project's root in its
//! own form, and the gap review reads the code's paths as it does (a file
//! the code names that isn't there, code that reads PolyWright's own
//! folder). The prefix is the project's setting when it has one; else it is
//! taken from the evidence of the code ([`detect`]): every quoted string
//! of the form `<scheme>://<path>` or `/<path>` whose path, from the
//! project's root, is a file of the project. When one prefix is so, it is
//! the project's, and is kept in its settings; when the code names files
//! from the root in several ways, the user is asked which is its root
//! ([`Roots::ask`]); when none is, there is no prefix, and only relative
//! paths are read as the project's files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use polywright_core::manifest::ProjectManifest;

use crate::references::quoted;
use crate::service::Service;

/// The prefix of a path from the root that is no scheme's: a web root's.
pub(crate) const SLASH: &str = "/";

/// The project's root prefix, and the ways the code names files from the
/// root when they disagree and the project has no setting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Roots {
    /// The prefix, set or found; `None` when there is none.
    pub(crate) prefix: Option<String>,
    /// The prefixes the code's paths each resolve with, when they are
    /// several and nothing says which is the root.
    pub(crate) several: Vec<String>,
}

impl Roots {
    /// Just `prefix`.
    pub(crate) fn of(prefix: &str) -> Self {
        Self {
            prefix: Some(prefix.to_owned()),
            several: Vec::new(),
        }
    }

    /// What to ask the user when the code names files from the root in
    /// several ways: a gap line, with the setting that answers it.
    pub(crate) fn ask(&self) -> Option<String> {
        (self.several.len() > 1).then(|| {
            let ways: Vec<String> = self.several.iter().map(|way| format!("{way:?}")).collect();
            format!(
                "The project's code names its files from the root as {}: say which its root is \
                 (root_prefix in .polywright/project.toml), so the files it names are checked.",
                ways.join(" and ")
            )
        })
    }

    /// `text`'s path from the root, when it starts with the prefix.
    pub(crate) fn strip<'a>(&self, text: &'a str) -> Option<&'a str> {
        text.strip_prefix(self.prefix.as_deref()?)
    }
}

/// The prefix `text` would be written with, from the root, and its path:
/// `scheme://path` or `/path` (not `//host`).
fn split(text: &str) -> Option<(&str, &str)> {
    if let Some((scheme, path)) = text.split_once("://") {
        let named = scheme
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
        let prefix = text.get(..scheme.len() + 3).unwrap_or(text);
        return named.then_some((prefix, path));
    }
    let path = text.strip_prefix(SLASH)?;
    (!path.starts_with('/')).then_some((SLASH, path))
}

/// The prefixes the code (`texts`, under `root`) names project files from
/// the root with, each with how many of the project's files it names.
pub(crate) fn detect(root: &Path, texts: &[(String, String)]) -> BTreeMap<String, usize> {
    let mut named: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (_, text) in texts {
        for line in text.lines() {
            for (prefix, path) in quoted(line).into_iter().filter_map(split) {
                if !path.is_empty() && root.join(path).is_file() {
                    named
                        .entry(prefix.to_owned())
                        .or_default()
                        .insert(path.to_owned());
                }
            }
        }
    }
    named
        .into_iter()
        .map(|(prefix, files)| (prefix, files.len()))
        .collect()
}

/// The roots `manifest` sets, else those the code under `root` (`texts`)
/// shows ([`detect`]).
pub(crate) fn roots(
    manifest: Option<&ProjectManifest>,
    root: &Path,
    texts: &[(String, String)],
) -> Roots {
    if let Some(prefix) = manifest.and_then(|manifest| manifest.root_prefix.as_deref()) {
        return Roots::of(prefix);
    }
    let found: Vec<String> = detect(root, texts).into_keys().collect();
    match found.as_slice() {
        [one] => Roots::of(one),
        _ => Roots {
            prefix: None,
            several: found,
        },
    }
}

impl Service {
    /// The project's roots ([`roots`]); one found in the code, where the
    /// project has a manifest with none, is kept in it, as the project's
    /// setting from then on.
    pub(crate) fn roots(&self, texts: &[(String, String)]) -> Roots {
        let manifest = self.manifest();
        let found = roots(manifest.as_ref(), &self.project.root, texts);
        if let (Some(mut manifest), Some(prefix)) = (manifest, &found.prefix)
            && manifest.root_prefix.is_none()
        {
            manifest.root_prefix = Some(prefix.clone());
            // A setting that can't be saved is found again next time.
            let _ = self.store.save_manifest(&manifest);
        }
        found
    }
}

#[cfg(test)]
mod tests;
