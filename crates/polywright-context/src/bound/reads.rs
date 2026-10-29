//! The binding manifest: where the project's code reads each item value
//! bound to it, so "the code reads this value" is a place in the code,
//! never a guess from a file being named.
//!
//! A values file the code loads is no promise that the code reads every
//! member of it: live run 14's beetle had `jump_velocity` in its values
//! file, a panel tuned it, and the beetle's script left it unread, so the
//! slider changed nothing. So each bound value names its read site
//! ([`ReadSite`]): the item, the field, and the file and line of the code
//! that reads it. The coder declares them in its report, PolyWright checks
//! each against the code before it is kept ([`verify`]), and the manifest
//! ([`CodeReads`]) is the project's: kept beside its other records, checked
//! again by the gap review against the code as it is then.
//!
//! A line reads a value in one of the two ways an item's values are bound
//! ([`super`]), the same in any language:
//!
//! - **by its key** ([`How::Key`]): the line quotes the field's name
//!   (`data["jump_velocity"]`, `get('speed')`), and the item has a values
//!   file with that member which some code of the project loads;
//! - **as a constant** ([`How::Constant`]): the line is the constant's
//!   own, marked `polywright: <item>.<field>` ([`super::MARKER`]), and the
//!   item's field is bound to it.
//!
//! A read site whose line has moved is found again when exactly one line of
//! its file reads the value; one that is gone, or several, is not read.

use serde::{Deserialize, Serialize};

use panel_spec::path::ProjectPath;

use super::{MARKER, VALUES_SLOT, values_of};
use crate::item::ItemRecord;

/// The file the manifest is kept in, in PolyWright's own folder.
pub const READS_FILE: &str = "reads.json";

/// One place the project's code reads one of an item's values.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadSite {
    /// The item, `kind/id`.
    pub item: String,
    /// The field, by name.
    pub field: String,
    /// The code file, from the project's root.
    pub path: ProjectPath,
    /// The line that reads it, from one.
    pub line: usize,
}

/// The project's binding manifest: every read site kept, one for each
/// item's field.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeReads {
    /// Its read sites, by item and field.
    #[serde(default)]
    pub reads: Vec<ReadSite>,
}

impl CodeReads {
    /// It with `sites` kept: each replaces the one for its item's field.
    pub fn keep(&mut self, sites: &[ReadSite]) {
        for site in sites {
            self.reads
                .retain(|old| (&old.item, &old.field) != (&site.item, &site.field));
            self.reads.push(site.clone());
        }
        self.reads.sort();
    }

    /// The read sites of the item `key`.
    pub fn of<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a ReadSite> + 'a {
        self.reads.iter().filter(move |site| site.item == key)
    }
}

/// How a line reads a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// It quotes the field's name: a key of the item's values file.
    Key,
    /// It is the constant marked for the item's field.
    Constant,
}

/// How `line` reads `item`'s `field`, if it does.
pub fn reads_on(line: &str, item: &str, field: &str) -> Option<How> {
    let marked = super::markers(line)
        .into_iter()
        .any(|marker| marker.item == item && marker.field == field);
    if marked {
        return Some(How::Constant);
    }
    let quoted = ['"', '\'']
        .iter()
        .any(|quote| line.contains(&format!("{quote}{field}{quote}")));
    quoted.then_some(How::Key)
}

/// Where `site` reads its value in `text` (its file's), and how: its own
/// line when that reads it, else the one line of the file that does;
/// `None` when no line does, or several and its own doesn't.
pub fn found_in(site: &ReadSite, text: &str) -> Option<(usize, How)> {
    let reads = |line: &str| reads_on(line, &site.item, &site.field);
    let lines: Vec<&str> = text.lines().collect();
    if let Some(how) = site
        .line
        .checked_sub(1)
        .and_then(|at| lines.get(at))
        .and_then(|line| reads(line))
    {
        return Some((site.line, how));
    }
    let mut found = lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| reads(line).map(|how| (at + 1, how)));
    match (found.next(), found.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

/// What a read site is checked against: the item it reads, and the
/// project's files as they are.
pub struct Code<'a> {
    /// The item, as it is.
    pub record: &'a ItemRecord,
    /// A project file's text, by its path; `None` when it isn't there.
    pub text: &'a dyn Fn(&ProjectPath) -> Option<String>,
    /// Whether some code of the project names the project file `path` (a
    /// values file), by its path or its folder.
    pub loads: &'a dyn Fn(&str) -> bool,
}

/// `site` checked against `code`: as it reads now (its line found again
/// when it moved), or why the code doesn't read it there, in words after
/// `<item>'s <field> is declared read at <path>:<line>, but`.
pub fn verify(site: &ReadSite, code: &Code<'_>) -> Result<ReadSite, String> {
    let path = &site.path;
    let Some(text) = (code.text)(path) else {
        return Err(format!("{path} is not there"));
    };
    let Some((line, how)) = found_in(site, &text) else {
        return Err(format!(
            "no line of {path} reads it: quote its key \"{}\" where the values file is read, \
             or mark its constant `{MARKER} {}.{}`",
            site.field, site.item, site.field
        ));
    };
    match how {
        How::Constant
            if !code
                .record
                .constants
                .iter()
                .any(|bound| bound.field == site.field) =>
        {
            Err(format!("its constant in {path} is not bound to it"))
        }
        How::Constant => Ok(ReadSite {
            line,
            ..site.clone()
        }),
        How::Key => {
            let values = code
                .record
                .parts
                .iter()
                .filter(|part| part.slot == VALUES_SLOT);
            let holds = values.into_iter().any(|part| {
                let members =
                    (code.text)(&part.path).and_then(|text| values_of(text.as_bytes()).ok());
                members.is_some_and(|members| members.contains_key(&site.field))
                    && (code.loads)(part.path.as_str())
            });
            match holds {
                true => Ok(ReadSite {
                    line,
                    ..site.clone()
                }),
                false => Err(format!(
                    "no values file of it that the code loads holds {}",
                    site.field
                )),
            }
        }
    }
}

#[cfg(test)]
mod tests;
